use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use parking_lot::Mutex;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpStream;
use tokio_rustls::TlsConnector;
use tokio_rustls::rustls::pki_types::{CertificateDer, ServerName};
use tokio_rustls::rustls::{ClientConfig, RootCertStore, crypto::ring};

use super::desk::Others as _;
use super::hub::{Encode, Out, Source};
use super::*;

#[path = "session_tests.rs"]
mod session;

#[derive(Default)]
struct Spy {
    listed: AtomicUsize,
    output: AtomicUsize,
    opened: AtomicUsize,
    live: Arc<AtomicUsize>,
    outs: Mutex<Vec<Out>>,
}

struct LiveGuard(Arc<AtomicUsize>);

impl Drop for LiveGuard {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::SeqCst);
    }
}

impl Encode for Spy {
    fn list(&self, change: &serde_json::Value) -> Vec<u8> {
        self.listed.fetch_add(1, Ordering::SeqCst);
        change.to_string().into_bytes()
    }

    fn output(&self, _: &str, bytes: &[u8]) -> Vec<u8> {
        self.output.fetch_add(1, Ordering::SeqCst);
        bytes.to_vec()
    }
}

impl Source for Spy {
    fn open(&self, _: &str, out: Out) -> Option<Box<dyn Send>> {
        self.opened.fetch_add(1, Ordering::SeqCst);
        self.live.fetch_add(1, Ordering::SeqCst);
        self.outs.lock().push(out);
        Some(Box::new(LiveGuard(Arc::clone(&self.live))))
    }
}

fn hub() -> (Arc<Spy>, Arc<Hub>) {
    let spy = Arc::new(Spy::default());
    (Arc::clone(&spy), Hub::new(spy.clone(), spy))
}

fn feeds() -> (Arc<AtomicUsize>, Feed) {
    let started = Arc::new(AtomicUsize::new(0));
    let count = Arc::clone(&started);
    let feed: Feed = Arc::new(move |_| {
        count.fetch_add(1, Ordering::SeqCst);
        Aborting(tokio::spawn(async {}))
    });
    (started, feed)
}

fn loopback() -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], 0))
}

fn phone(dir: &Path, bind: SocketAddr, ranges: Ranges) -> (Phone, Arc<Spy>, Arc<AtomicUsize>) {
    let (spy, hub) = hub();
    let (started, feed) = feeds();
    let access = Arc::new(Access::new(Clock::new()));
    let desk = Desk::new(
        "Home",
        Arc::new(super::desk_tests::Fake::default()),
        Arc::clone(&hub),
        Arc::clone(&access),
        Arc::new(|_| false),
    );
    (
        Phone::with_access(
            dir,
            bind,
            ranges,
            access,
            hub,
            desk,
            Arc::new(super::Flags::open(&dir.join("hidden"))),
            feed,
        ),
        spy,
        started,
    )
}

async fn on(dir: &Path) -> (Phone, SocketAddr) {
    let (phone, ..) = phone(dir, loopback(), Ranges::private().with_loopback());
    phone.turn_on().await.unwrap();
    let addr = phone.address().unwrap();
    (phone, addr)
}

struct Reply {
    status: u16,
    head: String,
    body: Vec<u8>,
}

fn parse(raw: &[u8]) -> Reply {
    let text = String::from_utf8_lossy(raw);
    let (head, _) = text.split_once("\r\n\r\n").unwrap_or((&text, ""));
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|code| code.parse().ok())
        .unwrap_or(0);
    let at = raw
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .map_or(raw.len(), |i| i + 4);
    Reply {
        status,
        head: head.to_owned(),
        body: raw.get(at..).unwrap_or_default().to_vec(),
    }
}

fn connector(phone: &Phone) -> TlsConnector {
    let authority = Authority::open(&phone.parts.dir).unwrap();
    let mut roots = RootCertStore::empty();
    roots
        .add(CertificateDer::from(authority.der().to_vec()))
        .unwrap();
    let config = ClientConfig::builder_with_provider(Arc::new(ring::default_provider()))
        .with_safe_default_protocol_versions()
        .unwrap()
        .with_root_certificates(roots)
        .with_no_client_auth();
    TlsConnector::from(Arc::new(config))
}

/// Over TLS trusting the authority; `None` when the server ended the connection unanswered.
async fn https(phone: &Phone, addr: SocketAddr, request: &str) -> Option<Reply> {
    let tcp = TcpStream::connect(addr).await.ok()?;
    let mut tls = connector(phone)
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await
        .ok()?;
    let request = format!(
        "{request}Host: localhost:{}\r\nConnection: close\r\n\r\n",
        addr.port()
    );
    tls.write_all(request.as_bytes()).await.ok()?;
    let mut raw = Vec::new();
    let _ = tls.read_to_end(&mut raw).await;
    (!raw.is_empty()).then(|| parse(&raw))
}

async fn plain(addr: SocketAddr, path: &str) -> Option<Reply> {
    let mut tcp = TcpStream::connect(addr).await.ok()?;
    let request = format!("GET {path} HTTP/1.1\r\nHost: x\r\nConnection: close\r\n\r\n");
    tcp.write_all(request.as_bytes()).await.ok()?;
    let mut raw = Vec::new();
    let _ = tcp.read_to_end(&mut raw).await;
    (!raw.is_empty()).then(|| parse(&raw))
}

async fn signed_in(phone: &Phone, addr: SocketAddr) -> String {
    let code = phone.access().issue_code();
    let reply = https(
        phone,
        addr,
        &format!("GET /signin?code={code} HTTP/1.1\r\n"),
    )
    .await
    .unwrap();
    assert_eq!(reply.status, 303);
    cookie(&reply)
}

fn cookie(reply: &Reply) -> String {
    reply
        .head
        .lines()
        .find_map(|line| line.strip_prefix("set-cookie: "))
        .and_then(|value| value.split(';').next())
        .unwrap()
        .to_owned()
}

fn within(secs: u64) -> Duration {
    Duration::from_secs(secs)
}

#[tokio::test]
async fn ph1_off_opens_no_port_and_no_work() {
    let probe = std::net::TcpListener::bind(loopback()).unwrap();
    let bind = probe.local_addr().unwrap();
    drop(probe);
    let dir = tempfile::tempdir().unwrap();
    let (phone, spy, started) = phone(dir.path(), bind, Ranges::private().with_loopback());
    phone.start().await.unwrap();
    assert!(phone.address().is_none());
    assert!(TcpStream::connect(bind).await.is_err(), "a port is open");
    assert_eq!(started.load(Ordering::SeqCst), 0, "feed started while off");
    assert_eq!(spy.opened.load(Ordering::SeqCst), 0);
}

#[tokio::test]
async fn ph1_the_switch_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _) = on(dir.path()).await;
    let fingerprint = first.fingerprint().unwrap();
    drop(first);
    let (second, ..) = phone(dir.path(), loopback(), Ranges::private().with_loopback());
    second.start().await.unwrap();
    let addr = second.address().expect("listens again");
    assert!(TcpStream::connect(addr).await.is_ok());
    assert_eq!(
        second.fingerprint().unwrap(),
        fingerprint,
        "the authority is made once"
    );
}

#[tokio::test]
async fn ph1_off_closes_the_port_and_signs_every_phone_out() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let cookie = signed_in(&phone, addr).await;
    let token = cookie.split_once('=').unwrap().1.to_owned();
    assert!(phone.access().session(&token).is_some());
    phone.turn_off().unwrap();
    assert!(phone.access().session(&token).is_none());
    assert!(phone.access().phones().is_empty());
    assert!(
        TcpStream::connect(addr).await.is_err(),
        "the port stayed open"
    );
    let (again, ..) = self::phone(dir.path(), loopback(), Ranges::private());
    again.start().await.unwrap();
    assert!(again.address().is_none(), "off is kept across a restart");
}

#[tokio::test]
async fn ph2_only_https_is_served() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    phone.access().open_download();
    assert!(plain(addr, "/").await.is_none(), "plain HTTP answered");
    assert!(plain(addr, "/api/events").await.is_none());
    let reply = https(&phone, addr, "GET / HTTP/1.1\r\n").await.unwrap();
    assert_eq!(reply.status, 401);
}

#[tokio::test]
async fn ph2_the_certificate_download_is_open_only_while_add_a_phone_is() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    assert!(
        plain(addr, "/roundup.crt").await.is_none(),
        "served before Add a phone"
    );
    phone.access().open_download();
    let reply = plain(addr, "/roundup.crt").await.unwrap();
    assert_eq!(reply.status, 200);
    assert_eq!(reply.body, Authority::open(dir.path()).unwrap().der());
    phone.access().clock().advance(within(1799));
    assert!(plain(addr, "/roundup.crt").await.is_some());
    let join = plain(addr, "/join").await.unwrap();
    assert_eq!(join.status, 200);
    assert!(join.head.to_lowercase().contains("content-type: text/html"));
    phone.access().clock().advance(within(2));
    assert!(
        plain(addr, "/roundup.crt").await.is_none(),
        "served after Add a phone ended"
    );
}

#[tokio::test]
async fn ph2_a_sign_in_code_is_single_use_and_expires() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let code = phone.access().issue_code();
    let request = format!("GET /signin?code={code} HTTP/1.1\r\n");
    let first = https(&phone, addr, &request).await.unwrap();
    assert_eq!(first.status, 303);
    assert!(
        !first.head.contains(&code),
        "the address after sign-in holds the code"
    );
    assert_eq!(https(&phone, addr, &request).await.unwrap().status, 401);
    let late = phone.access().issue_code();
    phone.access().clock().advance(within(1801));
    let request = format!("GET /signin?code={late} HTTP/1.1\r\n");
    assert_eq!(https(&phone, addr, &request).await.unwrap().status, 401);
}

#[tokio::test]
async fn ph2_a_refused_code_shows_the_expired_view_with_a_content_type() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let refused = https(&phone, addr, "GET /signin?code=nope HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(refused.status, 401);
    assert!(
        refused
            .head
            .to_lowercase()
            .contains("content-type: text/html")
    );
    assert!(String::from_utf8_lossy(&refused.body).contains("Add a phone"));
    let none = https(&phone, addr, "GET /api/list HTTP/1.1\r\n")
        .await
        .unwrap();
    assert!(
        none.head.to_lowercase().contains("content-type:"),
        "{}",
        none.head
    );
}

#[tokio::test]
async fn ph2_the_probe_and_the_manifest_need_no_session() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let probe = https(&phone, addr, "GET /ok HTTP/1.1\r\n").await.unwrap();
    assert_eq!(probe.status, 204);
    let manifest = https(&phone, addr, "GET /manifest.webmanifest HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(manifest.status, 200);
    assert!(String::from_utf8_lossy(&manifest.body).contains("\"standalone\""));
    let icon = https(&phone, addr, "GET /icon.png HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(icon.status, 200);
}

#[tokio::test]
async fn ph2_the_cookie_is_http_only_secure_strict() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let code = phone.access().issue_code();
    let reply = https(
        &phone,
        addr,
        &format!("GET /signin?code={code} HTTP/1.1\r\n"),
    )
    .await
    .unwrap();
    let set = reply
        .head
        .lines()
        .find(|line| line.starts_with("set-cookie: "))
        .unwrap();
    for attribute in ["HttpOnly", "Secure", "SameSite=Strict"] {
        assert!(set.contains(attribute), "{attribute} missing in {set}");
    }
}

#[tokio::test]
async fn ph2_no_session_or_foreign_origin_gets_401_and_no_agent_data() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let _watching = phone.parts.hub.connect();
    let reply = https(&phone, addr, "GET /api/events HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(reply.status, 401);
    let bad = https(
        &phone,
        addr,
        "GET / HTTP/1.1\r\nCookie: rup_phone=forged\r\n",
    )
    .await
    .unwrap();
    assert_eq!(bad.status, 401);
    let cookie = signed_in(&phone, addr).await;
    let ok = https(
        &phone,
        addr,
        &format!("GET / HTTP/1.1\r\nCookie: {cookie}\r\n"),
    )
    .await
    .unwrap();
    assert_eq!(ok.status, 200);
    let port = addr.port();
    let write = |origin: &str| {
        format!(
            "POST /api/x HTTP/1.1\r\nCookie: {cookie}\r\nOrigin: {origin}\r\nContent-Length: 0\r\n"
        )
    };
    for origin in ["https://evil.example", "https://localhost"] {
        assert_eq!(
            https(&phone, addr, &write(origin)).await.unwrap().status,
            401,
            "{origin}"
        );
    }
    let own = https(&phone, addr, &write(&format!("https://localhost:{port}")))
        .await
        .unwrap();
    assert_eq!(own.status, 404, "the page's own Origin reaches the handler");
    let socket = format!(
        "GET /api/events HTTP/1.1\r\nCookie: {cookie}\r\nUpgrade: websocket\r\nOrigin: https://evil.example\r\n"
    );
    assert_eq!(https(&phone, addr, &socket).await.unwrap().status, 401);
}

#[tokio::test]
async fn ph2_a_request_outside_the_private_ranges_is_refused_first() {
    let allowed = |ip: &str| Ranges::private().admits(ip.parse::<IpAddr>().unwrap());
    for ip in [
        "10.1.2.3",
        "172.16.0.1",
        "172.31.255.254",
        "192.168.1.9",
        "fe80::1",
        "::ffff:192.168.1.9",
    ] {
        assert!(allowed(ip), "{ip}");
    }
    for ip in [
        "8.8.8.8",
        "172.32.0.1",
        "192.169.0.1",
        "11.0.0.1",
        "fec0::1",
        "2001:db8::1",
        "127.0.0.1",
    ] {
        assert!(!allowed(ip), "{ip}");
    }
    let dir = tempfile::tempdir().unwrap();
    let (phone, ..) = phone(dir.path(), loopback(), Ranges::private());
    phone.turn_on().await.unwrap();
    let addr = phone.address().unwrap();
    assert!(
        https(&phone, addr, "GET /signin?code=x HTTP/1.1\r\n")
            .await
            .is_none()
    );
    assert!(plain(addr, "/roundup.crt").await.is_none());
}

#[tokio::test]
async fn ph2_the_sixth_failed_sign_in_in_a_minute_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    for _ in 0..5 {
        let reply = https(&phone, addr, "GET /signin?code=wrong HTTP/1.1\r\n")
            .await
            .unwrap();
        assert_eq!(reply.status, 401);
    }
    let sixth = https(&phone, addr, "GET /signin?code=wrong HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(sixth.status, 429);
    let code = phone.access().issue_code();
    let request = format!("GET /signin?code={code} HTTP/1.1\r\n");
    assert_eq!(
        https(&phone, addr, &request).await.unwrap().status,
        429,
        "a good code is refused too"
    );
    phone.access().clock().advance(within(61));
    assert_eq!(https(&phone, addr, &request).await.unwrap().status, 303);
}

#[tokio::test]
async fn ph2_sign_out_ends_that_phones_session_only() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let first = signed_in(&phone, addr).await;
    let second = signed_in(&phone, addr).await;
    let listed = phone.access().phones();
    assert_eq!(listed.len(), 2);
    assert!(listed.iter().all(|p| p.label == "Phone"));
    let open = contracts::phone::PhoneOpen {
        agent: "a".into(),
        name: "t1".into(),
    };
    phone.access().set_open(listed[1].id, Some(open.clone()));
    assert_eq!(phone.access().phones()[1].open, Some(open));
    assert_eq!(phone.access().phones()[0].open, None);
    assert!(phone.access().sign_out(listed[0].id));
    let get = |cookie: &str| format!("GET / HTTP/1.1\r\nCookie: {cookie}\r\n");
    assert_eq!(https(&phone, addr, &get(&first)).await.unwrap().status, 401);
    assert_eq!(
        https(&phone, addr, &get(&second)).await.unwrap().status,
        200
    );
    assert_eq!(phone.access().phones().len(), 1);
}

#[test]
fn ph10_no_phone_means_no_encode_and_no_send() {
    let (spy, hub) = hub();
    hub.list_changed(&serde_json::json!({"id": "a"}));
    assert_eq!(spy.listed.load(Ordering::SeqCst), 0);
    assert_eq!(
        spy.opened.load(Ordering::SeqCst),
        0,
        "subscribed with no phone"
    );
    let mut link = hub.connect();
    hub.list_changed(&serde_json::json!({"id": "a"}));
    assert_eq!(spy.listed.load(Ordering::SeqCst), 1);
    assert!(link.frames.try_recv().is_ok());
    drop(link);
    hub.list_changed(&serde_json::json!({"id": "a"}));
    assert_eq!(
        spy.listed.load(Ordering::SeqCst),
        1,
        "encoded for a phone that left"
    );
}

#[test]
fn ph10_output_is_subscribed_only_while_a_phone_has_the_terminal_open() {
    let (spy, hub) = hub();
    let mut first = hub.connect();
    let second = hub.connect();
    assert_eq!(
        spy.opened.load(Ordering::SeqCst),
        0,
        "connected, nothing open"
    );
    first.open("t1");
    second.open("t1");
    assert_eq!(spy.opened.load(Ordering::SeqCst), 1);
    assert_eq!(spy.live.load(Ordering::SeqCst), 1);
    let out = Arc::clone(&spy.outs.lock()[0]);
    out(0, b"hello");
    assert_eq!(first.frames.try_recv().unwrap().as_ref(), b"hello");
    first.close("t1");
    assert_eq!(
        spy.live.load(Ordering::SeqCst),
        1,
        "another phone still has it open"
    );
    second.close("t1");
    assert_eq!(
        spy.live.load(Ordering::SeqCst),
        0,
        "subscribed with nobody watching"
    );
    out(5, b"late");
    assert_eq!(
        spy.output.load(Ordering::SeqCst),
        1,
        "encoded with nobody watching"
    );
    first.open("t2");
    drop(first);
    assert_eq!(
        spy.live.load(Ordering::SeqCst),
        0,
        "a phone that left kept its subscription"
    );
}

#[tokio::test]
async fn ph3_the_list_is_served_to_a_signed_in_phone_only() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let none = https(&phone, addr, "GET /api/list HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(none.status, 401);
    let cookie = signed_in(&phone, addr).await;
    let list = https(
        &phone,
        addr,
        &format!("GET /api/list HTTP/1.1\r\nCookie: {cookie}\r\n"),
    )
    .await
    .unwrap();
    assert_eq!(list.status, 200);
    let body: serde_json::Value = serde_json::from_slice(&list.body).unwrap();
    assert_eq!(body["projects"][0]["project"], "Home");
}

#[tokio::test]
async fn ph3_the_page_is_served_to_a_signed_in_phone_only() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let none = https(&phone, addr, "GET /page.js HTTP/1.1\r\n")
        .await
        .unwrap();
    assert_eq!(none.status, 401);
    assert!(!String::from_utf8_lossy(&none.body).contains("Terminal"));
    let cookie = signed_in(&phone, addr).await;
    for path in [
        "/",
        "/page.js",
        "/state.js",
        "/input.js",
        "/draft.js",
        "/vendor/xterm.mjs",
    ] {
        let got = https(
            &phone,
            addr,
            &format!("GET {path} HTTP/1.1\r\nCookie: {cookie}\r\n"),
        )
        .await
        .unwrap();
        assert_eq!(got.status, 200, "{path}");
        assert!(!got.body.is_empty(), "{path}");
        if path == "/vendor/xterm.mjs" {
            assert!(got.head.contains("content-encoding: gzip"), "{}", got.head);
            let mut sent = Vec::new();
            let mut gz = flate2::read::GzDecoder::new(got.body.as_slice());
            std::io::Read::read_to_end(&mut gz, &mut sent).unwrap();
            assert!(sent == include_bytes!("../../page/vendor/xterm.mjs"));
        }
    }
}

/// Lets the server accept what has connected before the paused clock moves.
async fn settle() {
    for _ in 0..200 {
        tokio::task::yield_now().await;
    }
}

async fn settle_in_real_time() {
    tokio::time::sleep(Duration::from_millis(200)).await;
}

/// True when the server has closed `tcp` (end of stream or reset), without the client sending.
async fn closed(tcp: &mut TcpStream) -> bool {
    let mut byte = [0u8; 1];
    tokio::time::timeout(Duration::from_millis(50), tcp.read(&mut byte))
        .await
        .is_ok()
}

#[tokio::test(start_paused = true)]
async fn ph11_a_connection_that_sends_nothing_is_closed_after_ten_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let (_phone, addr) = on(dir.path()).await;
    let mut tcp = TcpStream::connect(addr).await.unwrap();
    settle().await;
    tokio::time::sleep(within(9)).await;
    assert!(!closed(&mut tcp).await, "closed before 10 s");
    tokio::time::sleep(within(2)).await;
    assert!(closed(&mut tcp).await, "still open after 10 s");
}

#[tokio::test(start_paused = true)]
async fn ph11_a_stalled_tls_handshake_is_closed_after_ten_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let (_phone, addr) = on(dir.path()).await;
    let mut tcp = TcpStream::connect(addr).await.unwrap();
    tcp.write_all(&[0x16, 0x03, 0x01]).await.unwrap();
    settle().await;
    tokio::time::sleep(within(9)).await;
    assert!(!closed(&mut tcp).await, "closed before 10 s");
    tokio::time::sleep(within(2)).await;
    assert!(closed(&mut tcp).await, "still open after 10 s");
}

#[tokio::test]
async fn ph11_the_sixty_fifth_open_connection_is_closed_unread() {
    let dir = tempfile::tempdir().unwrap();
    let (_phone, addr) = on(dir.path()).await;
    let mut open_ones = Vec::new();
    for _ in 0..64 {
        open_ones.push(TcpStream::connect(addr).await.unwrap());
    }
    settle_in_real_time().await;
    let mut extra = TcpStream::connect(addr).await.unwrap();
    settle_in_real_time().await;
    assert!(closed(&mut extra).await, "the 65th was kept");
    for tcp in &mut open_ones {
        assert!(!closed(tcp).await, "one of the 64 was closed");
    }
}

#[tokio::test]
async fn ph11_a_closed_connection_frees_its_slot() {
    let dir = tempfile::tempdir().unwrap();
    let (phone, addr) = on(dir.path()).await;
    let mut open_ones = Vec::new();
    for _ in 0..64 {
        open_ones.push(TcpStream::connect(addr).await.unwrap());
    }
    settle_in_real_time().await;
    drop(open_ones.pop());
    settle_in_real_time().await;
    phone.access().open_download();
    assert_eq!(plain(addr, "/roundup.crt").await.unwrap().status, 200);
}

#[tokio::test]
async fn ph12_two_daemons_turning_phone_access_on_bind_one_port() {
    let dir = tempfile::tempdir().unwrap();
    let (first, second) = (on(dir.path()).await.0, on(dir.path()).await.0);
    assert!(first.serving.lock().is_some());
    assert!(second.serving.lock().is_none());
    assert_eq!(first.address(), second.address());
    assert!(second.enabled());
}

#[tokio::test(start_paused = true)]
async fn ph12_the_port_passes_to_another_daemon_when_its_holder_stops() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _) = on(dir.path()).await;
    let (second, _) = on(dir.path()).await;
    drop(first);
    tokio::time::sleep(WATCH * 2).await;
    assert!(second.serving.lock().is_some());
    assert!(second.enabled());
}

#[tokio::test]
async fn ph13_listen_reports_who_holds_the_port() {
    let dir = tempfile::tempdir().unwrap();
    let serving = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let bind = serving.local_addr().unwrap();
    let (phone, ..) = phone(dir.path(), bind, Ranges::private());
    let err = phone.turn_on().await.unwrap_err();
    let message = err.to_string();
    assert!(
        message.starts_with(&format!("Port {} is in use by ", bind.port())),
        "{message}"
    );
    assert!(message.ends_with("Quit it, then turn this on again."));
    assert!(!phone.enabled());
}

#[tokio::test]
async fn ph12_the_switch_reads_the_same_in_every_project() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _) = on(dir.path()).await;
    let (second, ..) = phone(dir.path(), loopback(), Ranges::private());
    assert!(second.enabled());
    assert_eq!(first.address(), second.address());
    first.turn_off().unwrap();
    assert!(!second.enabled());
    assert_eq!(second.address(), None);
}

#[tokio::test]
async fn ph14_each_mac_wide_resource_is_shared_or_per_project() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _) = on(dir.path()).await;
    let (second, _) = on(dir.path()).await;
    for shared in ["enabled", "address", "server.lock"] {
        assert!(first.parts.dir.join(shared).exists(), "{shared}");
        assert_eq!(first.parts.dir, second.parts.dir);
    }
    assert!(second.serving.lock().is_none());
}

#[tokio::test]
async fn ph12_a_daemon_that_does_not_serve_asks_the_one_that_does() {
    let dir = tempfile::tempdir().unwrap();
    let (first, _) = phone_at(dir.path(), "/tmp/a.sock").await;
    let (second, _) = phone_at(dir.path(), "/tmp/b.sock").await;
    assert_eq!(first.elsewhere(), None);
    assert_eq!(second.elsewhere(), Some("/tmp/a.sock".into()));
    first.turn_off().unwrap();
    assert_eq!(second.elsewhere(), None);
}

async fn phone_at(dir: &Path, socket: &str) -> (Phone, SocketAddr) {
    let (mut phone, ..) = phone(dir, loopback(), Ranges::private());
    phone.parts.socket = Some(socket.into());
    phone.turn_on().await.unwrap();
    let addr = phone.address().unwrap();
    (phone, addr)
}

/// Another Project's Daemon: a socket that answers what the desk asks of it, line by line.
struct Other {
    resized: Mutex<Vec<(String, u16, u16)>>,
}

impl Other {
    fn answer(&self, method: &str, params: &serde_json::Value) -> serde_json::Value {
        match method {
            "rail.tree" => serde_json::json!([super::desk_tests::node("b1", "needs-you", 5, "1")]),
            "terminal.snapshot" => {
                serde_json::json!({"cols": 90, "rows": 30, "after": 0, "data": ""})
            }
            _ => {
                let size = |key: &str| u16::try_from(params[key].as_u64().unwrap()).unwrap();
                let id = params["id"].as_str().unwrap().to_owned();
                self.resized.lock().push((id, size("cols"), size("rows")));
                serde_json::Value::Null
            }
        }
    }

    fn serve(self: &Arc<Self>, listener: tokio::net::UnixListener) {
        use tokio::io::{AsyncBufReadExt, BufReader};
        let other = Arc::clone(self);
        tokio::spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                let other = Arc::clone(&other);
                tokio::spawn(async move {
                    let (read, mut write) = stream.into_split();
                    let mut lines = BufReader::new(read).lines();
                    while let Ok(Some(line)) = lines.next_line().await {
                        let call: serde_json::Value = serde_json::from_str(&line).unwrap();
                        let result =
                            other.answer(call["method"].as_str().unwrap(), &call["params"]);
                        let reply = serde_json::json!({"jsonrpc": "2.0", "id": call["id"], "result": result});
                        write
                            .write_all(format!("{reply}\n").as_bytes())
                            .await
                            .unwrap();
                    }
                });
            }
        });
    }
}

#[tokio::test]
async fn ph12_a_daemon_listed_under_two_sockets_is_one_project_and_never_the_servers_own() {
    let dir = tempfile::tempdir().unwrap();
    let on = |project: &str, cwd: &str, socket: &str| {
        let entry = peers::Entry {
            project: project.to_owned(),
            cwd: cwd.into(),
            socket: socket.into(),
            hidden: "none".into(),
        };
        let peers = Peers::new(dir.path(), Some(entry));
        peers.register().unwrap();
        peers
    };
    let sockets = tempfile::tempdir().unwrap();
    let other = Arc::new(Other {
        resized: Mutex::default(),
    });
    let [old, new] = ["2-old.sock", "3-new.sock"].map(|name| {
        let socket = sockets.path().join(name);
        other.serve(tokio::net::UnixListener::bind(&socket).unwrap());
        socket.display().to_string()
    });
    let server = on("Home", "/home", "/tmp/3-new.sock");
    let _listed = [
        on("Other", "/other", &old),
        on("Other", "/other", &new),
        on("Home", "/home", "/tmp/2-old-home.sock"),
    ];

    let names: Vec<String> = server.projects().into_iter().map(|p| p.name).collect();
    assert_eq!(names, ["Other"]);

    // PH7: the Start sheet picks from the page's list, one row per Project.
    let (_, hub) = hub();
    let desk = Desk::among(
        "Home",
        Arc::new(super::desk_tests::Fake::default()),
        server,
        hub,
        Arc::new(Access::new(Clock::new())),
        Arc::new(|_| false),
    );
    let listing = desk.list(0).await.unwrap();
    let rows: Vec<&str> = listing
        .projects
        .iter()
        .map(|p| p.project.as_str())
        .collect();
    assert_eq!(rows, ["Home", "Other"]);
}

#[tokio::test]
async fn ph12_a_phone_signed_in_through_one_daemon_sees_the_other_projects_agents() {
    let dir = tempfile::tempdir().unwrap();
    let home = tempfile::tempdir().unwrap();
    let other = Arc::new(Other {
        resized: Mutex::default(),
    });
    let socket = home.path().join("b.sock");
    other.serve(tokio::net::UnixListener::bind(&socket).unwrap());
    let entry = |project: &str, socket: &Path| peers::Entry {
        project: project.to_owned(),
        cwd: home.path().join(project),
        socket: socket.to_owned(),
        hidden: home.path().join("none"),
    };
    let _b = Peers::new(dir.path(), Some(entry("Other", &socket)));
    _b.register().unwrap();
    let a = Peers::new(dir.path(), Some(entry("Home", &home.path().join("a.sock"))));
    a.register().unwrap();

    let (spy, hub) = hub();
    let access = Arc::new(Access::new(Clock::new()));
    let desk = Desk::among(
        "Home",
        Arc::new(super::desk_tests::Fake::default()),
        a,
        Arc::clone(&hub),
        Arc::clone(&access),
        Arc::new(|_| false),
    );
    let (_, feed) = feeds();
    let phone = Phone::with_access(
        dir.path(),
        loopback(),
        Ranges::private().with_loopback(),
        access,
        hub,
        desk,
        Arc::new(Flags::open(&dir.path().join("hidden"))),
        feed,
    );
    phone.turn_on().await.unwrap();
    let addr = phone.address().unwrap();
    let cookie = signed_in(&phone, addr).await;

    let list = https(
        &phone,
        addr,
        &format!("GET /api/list HTTP/1.1\r\nCookie: {cookie}\r\n"),
    )
    .await
    .unwrap();
    let body: serde_json::Value = serde_json::from_slice(&list.body).unwrap();
    assert_eq!(body["projects"][1]["project"], "Other");
    assert_eq!(body["projects"][1]["waiting"][0]["id"], "b1");

    let _watching = phone.parts.hub.connect_as(phone.access().phones()[0].id);
    let json = r#"{"id":"b1","cols":50,"rows":20}"#;
    let tcp = TcpStream::connect(addr).await.unwrap();
    let mut tls = connector(&phone)
        .connect(ServerName::try_from("localhost").unwrap(), tcp)
        .await
        .unwrap();
    let request = format!(
        "POST /api/open HTTP/1.1\r\nHost: localhost:{port}\r\nCookie: {cookie}\r\nOrigin: https://localhost:{port}\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{json}",
        json.len(),
        port = addr.port()
    );
    tls.write_all(request.as_bytes()).await.unwrap();
    let mut raw = Vec::new();
    let _ = tls.read_to_end(&mut raw).await;
    let open = parse(&raw);
    assert_eq!(open.status, 200, "{}", String::from_utf8_lossy(&open.body));
    assert_eq!(spy.opened.load(Ordering::SeqCst), 1);
    assert_eq!(
        other.resized.lock().as_slice(),
        [("t-b1".to_owned(), 50, 20)]
    );
}
