//! PH2: the one port. A TLS connection is the page; the one plain-HTTP response is the
//! certificate, while Add a phone is open.

use std::convert::Infallible;
use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::pin::Pin;
use std::sync::Arc;
use std::task::{Context, Poll};
use std::time::Duration;

use bytes::Bytes;
use http_body_util::{BodyExt, Full, Limited, combinators::BoxBody};
use hyper::body::{Frame, Incoming};
use hyper::header::{self, HeaderValue};
use hyper::{Method, Request, Response, StatusCode};
use hyper_util::rt::TokioIo;
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc};
use tokio::task::{JoinHandle, JoinSet};
use tokio_rustls::TlsAcceptor;
use tokio_rustls::rustls::pki_types::{CertificateDer, PrivateKeyDer, PrivatePkcs8KeyDer};
use tokio_rustls::rustls::{ServerConfig, crypto::ring};

use super::access::{Access, Ranges, SignIn};
use super::authority::Authority;
use super::desk::{Desk, Refusal, key_bytes, now_ms};
use super::hub::Hub;

const COOKIE: &str = "rup_phone";
/// The first byte of a TLS handshake.
const TLS: u8 = 0x16;
/// PH11: how long a connection may take to send its first byte, and to finish a TLS handshake.
const OPENING: Duration = Duration::from_secs(10);
/// PH11: open connections past this are closed unread.
const MAX_CONNECTIONS: usize = 64;

pub(super) type Body = BoxBody<Bytes, Infallible>;

pub(super) struct Shared {
    pub(super) access: Arc<Access>,
    pub(super) ranges: Ranges,
    pub(super) hub: Arc<Hub>,
    pub(super) desk: Arc<Desk>,
    /// The authority's certificate, which Add a phone offers.
    pub(super) certificate: Vec<u8>,
}

/// Dropping it closes the port and every connection.
pub(super) struct Server {
    address: SocketAddr,
    plain: Option<u16>,
    tasks: Vec<JoinHandle<()>>,
}

impl Drop for Server {
    fn drop(&mut self) {
        for task in &self.tasks {
            task.abort();
        }
    }
}

/// The port a phone is sent to without typing it: plain HTTP reaches the steps page there.
const PLAIN_PORT: u16 = 80;

impl Server {
    pub(super) async fn start(
        bind: SocketAddr,
        authority: &Authority,
        names: &[String],
        shared: Shared,
    ) -> io::Result<Self> {
        let mut hosts: Vec<IpAddr> = vec![IpAddr::from([127, 0, 0, 1])];
        hosts.extend(local_address());
        let (cert, key) = authority.serve_for(&hosts, names)?;
        let tls = ServerConfig::builder_with_provider(Arc::new(ring::default_provider()))
            .with_safe_default_protocol_versions()
            .map_err(io::Error::other)?
            .with_no_client_auth()
            .with_single_cert(
                vec![CertificateDer::from(cert)],
                PrivateKeyDer::Pkcs8(PrivatePkcs8KeyDer::from(key)),
            )
            .map_err(io::Error::other)?;
        let acceptor = TlsAcceptor::from(Arc::new(tls));
        let listener = TcpListener::bind(bind).await?;
        let address = listener.local_addr()?;
        let shared = Arc::new(shared);
        let slots = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        let mut tasks = vec![tokio::spawn(accepting(
            listener,
            acceptor.clone(),
            Arc::clone(&shared),
            Arc::clone(&slots),
        ))];
        // The production port is 443; the steps page then also answers on 80, so the code
        // shows no port. A taken 80 leaves the page on the one port.
        let plain = if address.port() == 443 {
            match TcpListener::bind(SocketAddr::new(bind.ip(), PLAIN_PORT)).await {
                Ok(listener) => {
                    tasks.push(tokio::spawn(accepting(listener, acceptor, shared, slots)));
                    Some(PLAIN_PORT)
                }
                Err(_) => None,
            }
        } else {
            None
        };
        Ok(Self {
            address,
            plain,
            tasks,
        })
    }

    /// The port plain HTTP answers on besides the HTTPS one, when there is one.
    pub(super) fn plain_port(&self) -> Option<u16> {
        self.plain
    }

    pub(super) fn address(&self) -> SocketAddr {
        self.address
    }
}

async fn accepting(
    listener: TcpListener,
    acceptor: TlsAcceptor,
    shared: Arc<Shared>,
    slots: Arc<Semaphore>,
) {
    // Ending the accept task drops the set, which ends every connection.
    let mut connections = JoinSet::new();
    loop {
        let Ok((stream, peer)) = listener.accept().await else {
            continue;
        };
        // PH2: a request from outside the private ranges is refused before anything else.
        if !shared.ranges.admits(peer.ip()) {
            continue;
        }
        let Ok(slot) = Arc::clone(&slots).try_acquire_owned() else {
            continue;
        };
        connections.spawn(connection(
            stream,
            acceptor.clone(),
            Arc::clone(&shared),
            slot,
        ));
        while connections.try_join_next().is_some() {}
    }
}

/// The address a phone on this network reaches this Mac by; no packet is sent.
pub(super) fn local_address() -> Option<IpAddr> {
    let probe = UdpSocket::bind("0.0.0.0:0").ok()?;
    probe.connect("192.168.0.1:9").ok()?;
    probe.local_addr().ok().map(|addr| addr.ip())
}

async fn connection(
    stream: TcpStream,
    acceptor: TlsAcceptor,
    shared: Arc<Shared>,
    _slot: OwnedSemaphorePermit,
) {
    let mut first = [0u8; 1];
    if !matches!(
        tokio::time::timeout(OPENING, stream.peek(&mut first)).await,
        Ok(Ok(1))
    ) {
        return;
    }
    let served = if first[0] == TLS {
        let Ok(Ok(stream)) = tokio::time::timeout(OPENING, acceptor.accept(stream)).await else {
            return;
        };
        hyper::server::conn::http1::Builder::new()
            .serve_connection(
                TokioIo::new(stream),
                hyper::service::service_fn(move |req| page(req, Arc::clone(&shared))),
            )
            .await
    } else {
        hyper::server::conn::http1::Builder::new()
            .serve_connection(
                TokioIo::new(stream),
                hyper::service::service_fn(move |req| download(req, Arc::clone(&shared))),
            )
            .await
    };
    drop(served);
}

fn reply(status: StatusCode, body: impl Into<Bytes>) -> Response<Body> {
    let mut response = Response::new(Full::new(body.into()).boxed());
    *response.status_mut() = status;
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/plain; charset=utf-8"),
    );
    response
}

fn html(status: StatusCode, body: &'static str) -> Response<Body> {
    let mut response = reply(status, body);
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/html; charset=utf-8"),
    );
    response
}

/// The files a phone may read before it is signed in: they hold no secret and the Home Screen
/// fetches them without the cookie.
fn open_file(path: &str) -> Option<Response<Body>> {
    let (kind, body): (&'static str, &'static [u8]) = match path {
        "/manifest.webmanifest" => (
            "application/manifest+json",
            include_bytes!("../../page/manifest.webmanifest"),
        ),
        "/icon.png" => ("image/png", include_bytes!("../../page/icon.png")),
        _ => return None,
    };
    let mut response = reply(StatusCode::OK, Bytes::from_static(body));
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    Some(response)
}

/// PH2: the plain-HTTP responses: the steps page and the certificate, while Add a phone is
/// open. Any other plain request ends the connection unanswered.
async fn download(
    req: Request<Incoming>,
    shared: Arc<Shared>,
) -> Result<Response<Body>, &'static str> {
    if req.method() != Method::GET || !shared.access.download_open() {
        return Err("plain HTTP is for the certificate only");
    }
    match req.uri().path() {
        "/join" => Ok(html(StatusCode::OK, include_str!("../../page/join.html"))),
        "/roundup.crt" => {
            let mut response = reply(StatusCode::OK, shared.certificate.clone());
            response.headers_mut().insert(
                header::CONTENT_TYPE,
                HeaderValue::from_static("application/x-x509-ca-cert"),
            );
            Ok(response)
        }
        path => open_file(path).ok_or("plain HTTP is for the certificate only"),
    }
}

fn token(req: &Request<Incoming>) -> Option<&str> {
    req.headers()
        .get_all(header::COOKIE)
        .iter()
        .filter_map(|value| value.to_str().ok())
        .flat_map(|value| value.split(';'))
        .find_map(|pair| pair.trim().strip_prefix(COOKIE)?.strip_prefix('='))
}

/// PH2: a write or a socket must come from the page itself.
fn from_the_page(req: &Request<Incoming>) -> bool {
    let reads = matches!(*req.method(), Method::GET | Method::HEAD);
    let socket = req.headers().contains_key(header::UPGRADE);
    if reads && !socket {
        return true;
    }
    let host = req
        .headers()
        .get(header::HOST)
        .and_then(|h| h.to_str().ok());
    let origin = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|o| o.to_str().ok());
    matches!((host, origin), (Some(host), Some(origin)) if origin == format!("https://{host}"))
}

fn query(req: &Request<Incoming>, name: &str) -> Option<String> {
    req.uri()
        .query()?
        .split('&')
        .find_map(|pair| pair.strip_prefix(name)?.strip_prefix('='))
        .map(str::to_owned)
}

async fn page(req: Request<Incoming>, shared: Arc<Shared>) -> Result<Response<Body>, Infallible> {
    if req.uri().path() == "/signin" && req.method() == Method::GET {
        return Ok(sign_in(&req, &shared));
    }
    if req.method() == Method::GET {
        // The join page asks this to learn whether the phone trusts the certificate yet.
        if req.uri().path() == "/ok" {
            return Ok(reply(StatusCode::NO_CONTENT, ""));
        }
        if let Some(file) = open_file(req.uri().path()) {
            return Ok(file);
        }
    }
    let Some((phone, ended)) = token(&req).and_then(|t| shared.access.session(t)) else {
        return Ok(unauthorized(req.uri().path()));
    };
    if !from_the_page(&req) {
        return Ok(unauthorized(req.uri().path()));
    }
    let method = req.method().clone();
    let path = req.uri().path().to_owned();
    if method == Method::GET
        && let Some(file) = asset(&path)
    {
        return Ok(file);
    }
    Ok(match (&method, path.as_str()) {
        (&Method::GET, "/api/events") => events(&shared, phone, ended),
        (&Method::GET, "/api/list") => list(&shared).await,
        (&Method::POST, "/api/close") => {
            shared.desk.close(phone).await;
            reply(StatusCode::NO_CONTENT, "")
        }
        (&Method::POST, "/api/undo") => match body(req).await {
            Some(body) => {
                shared.desk.undo(text(&body, "id"));
                reply(StatusCode::NO_CONTENT, "")
            }
            None => reply(StatusCode::BAD_REQUEST, ""),
        },
        (&Method::POST, "/api/open" | "/api/done" | "/api/key" | "/api/write" | "/api/start") => {
            match body(req).await {
                Some(body) => act(&shared, phone, &path, &body).await,
                None => reply(StatusCode::BAD_REQUEST, ""),
            }
        }
        // A browser typing an unknown address is sent to the page, never handed an empty body.
        (&Method::GET, _) if !path.starts_with("/api/") => {
            let mut response = reply(StatusCode::SEE_OTHER, "");
            response
                .headers_mut()
                .insert(header::LOCATION, HeaderValue::from_static("/"));
            response
        }
        _ => reply(StatusCode::NOT_FOUND, ""),
    })
}

/// PH2: 401 for a request without a session: JSON for the page's own `/api/*` calls, and for
/// any other path, a browser opening a page, a page saying how to sign in. An empty
/// `text/plain` reply is saved by iOS Safari as `document.txt`.
fn unauthorized(path: &str) -> Response<Body> {
    if path.starts_with("/api/") {
        let mut response = reply(
            StatusCode::UNAUTHORIZED,
            r#"{"error":"signed out","action":"Open Settings › Phone › Add a phone on your Mac and scan the code"}"#,
        );
        response.headers_mut().insert(
            header::CONTENT_TYPE,
            HeaderValue::from_static("application/json"),
        );
        response
    } else {
        html(
            StatusCode::UNAUTHORIZED,
            include_str!("../../page/signed-out.html"),
        )
    }
}

/// The Phone page's own files, served to a signed-in phone.
fn asset(path: &str) -> Option<Response<Body>> {
    if path == "/vendor/xterm.mjs" {
        return Some(xterm());
    }
    let (kind, body) = match path {
        "/" => ("text/html", include_str!("../../page/index.html")),
        "/page.css" => ("text/css", include_str!("../../page/page.css")),
        "/page.js" => ("text/javascript", include_str!("../../page/page.js")),
        "/state.js" => ("text/javascript", include_str!("../../page/state.js")),
        "/api.js" => ("text/javascript", include_str!("../../page/api.js")),
        "/input.js" => ("text/javascript", include_str!("../../page/input.js")),
        "/draft.js" => ("text/javascript", include_str!("../../page/draft.js")),
        "/vendor/xterm.css" => ("text/css", include_str!("../../page/vendor/xterm.css")),
        "/vendor/addon-fit.mjs" => (
            "text/javascript",
            include_str!("../../page/vendor/addon-fit.mjs"),
        ),
        _ => return None,
    };
    let mut response = reply(StatusCode::OK, body);
    response
        .headers_mut()
        .insert(header::CONTENT_TYPE, HeaderValue::from_static(kind));
    Some(response)
}

/// The page's Terminal, gzipped whatever the request accepts: every browser that runs modules reads gzip.
fn xterm() -> Response<Body> {
    let gz: &'static [u8] = include_bytes!(concat!(env!("OUT_DIR"), "/xterm.mjs.gz"));
    let mut response = reply(StatusCode::OK, gz);
    let headers = response.headers_mut();
    headers.insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/javascript"),
    );
    headers.insert(header::CONTENT_ENCODING, HeaderValue::from_static("gzip"));
    response
}

/// A write's JSON body, at most 64 KiB.
async fn body(req: Request<Incoming>) -> Option<serde_json::Value> {
    let bytes = Limited::new(req.into_body(), 64 * 1024)
        .collect()
        .await
        .ok()?
        .to_bytes();
    serde_json::from_slice(&bytes).ok()
}

fn text<'a>(body: &'a serde_json::Value, field: &str) -> &'a str {
    body.get(field).and_then(|v| v.as_str()).unwrap_or_default()
}

fn size(body: &serde_json::Value, field: &str) -> u16 {
    body.get(field)
        .and_then(serde_json::Value::as_u64)
        .and_then(|n| u16::try_from(n).ok())
        .unwrap_or(0)
}

fn json(value: &impl serde::Serialize) -> Response<Body> {
    let mut response = reply(
        StatusCode::OK,
        serde_json::to_vec(value).unwrap_or_default(),
    );
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("application/json"),
    );
    response
}

fn refused(refusal: Refusal) -> Response<Body> {
    reply(
        match refusal {
            Refusal::NotAllowed => StatusCode::FORBIDDEN,
            Refusal::Gone => StatusCode::NOT_FOUND,
            Refusal::Failed => StatusCode::BAD_GATEWAY,
        },
        "",
    )
}

async fn list(shared: &Shared) -> Response<Body> {
    match shared.desk.list(now_ms()).await {
        Ok(listing) => json(&listing),
        Err(_) => reply(StatusCode::BAD_GATEWAY, ""),
    }
}

/// PH4 to PH7: what the page does to the Agent it shows.
async fn act(shared: &Shared, phone: u32, path: &str, body: &serde_json::Value) -> Response<Body> {
    let desk = &shared.desk;
    let done = |result: Result<(), Refusal>| match result {
        Ok(()) => reply(StatusCode::NO_CONTENT, ""),
        Err(refusal) => refused(refusal),
    };
    match path {
        "/api/open" => match desk
            .open(
                phone,
                text(body, "id"),
                size(body, "cols"),
                size(body, "rows"),
            )
            .await
        {
            Ok(terminal) => json(&serde_json::json!({"terminal": terminal})),
            Err(refusal) => refused(refusal),
        },
        "/api/done" => done(desk.mark_done(text(body, "id")).await),
        "/api/write" => done(desk.write(phone, text(body, "text").as_bytes()).await),
        "/api/key" => match key_bytes(text(body, "name")) {
            Some(bytes) => done(desk.write(phone, bytes).await),
            None => reply(StatusCode::BAD_REQUEST, ""),
        },
        _ => match desk
            .start(
                phone,
                text(body, "project"),
                text(body, "prompt"),
                size(body, "cols"),
                size(body, "rows"),
            )
            .await
        {
            Ok(started) => json(&started),
            Err(refusal) => refused(refusal),
        },
    }
}

/// PH2: the code is traded for the cookie, and the address no longer holds it.
fn sign_in(req: &Request<Incoming>, shared: &Shared) -> Response<Body> {
    let label = req
        .headers()
        .get(header::USER_AGENT)
        .and_then(|agent| agent.to_str().ok())
        .map_or("Phone", phone_name);
    match shared
        .access
        .sign_in(&query(req, "code").unwrap_or_default(), label)
    {
        SignIn::Granted(token) => {
            let mut response = reply(StatusCode::SEE_OTHER, "");
            response
                .headers_mut()
                .insert(header::LOCATION, HeaderValue::from_static("/"));
            if let Ok(cookie) = HeaderValue::from_str(&format!(
                "{COOKIE}={token}; HttpOnly; Secure; SameSite=Strict; Path=/; Max-Age=315360000"
            )) {
                response.headers_mut().insert(header::SET_COOKIE, cookie);
            }
            response
        }
        SignIn::Refused => html(
            StatusCode::UNAUTHORIZED,
            include_str!("../../page/expired.html"),
        ),
        SignIn::TooMany => html(
            StatusCode::TOO_MANY_REQUESTS,
            include_str!("../../page/expired.html"),
        ),
    }
}

fn phone_name(agent: &str) -> &str {
    ["iPhone", "iPad", "Android"]
        .into_iter()
        .find(|name| agent.contains(name))
        .unwrap_or("Phone")
}

/// A stream of the frames a connected phone is sent, ended with its session.
struct Frames(mpsc::Receiver<Bytes>);

impl hyper::body::Body for Frames {
    type Data = Bytes;
    type Error = Infallible;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, Infallible>>> {
        self.0
            .poll_recv(cx)
            .map(|bytes| bytes.map(|b| Ok(Frame::data(b))))
    }
}

/// PH17: how long a phone's view outlives its event stream.
const RECONNECT_GRACE: std::time::Duration = std::time::Duration::from_secs(3);

pub(super) fn events(
    shared: &Shared,
    phone: u32,
    mut ended: tokio::sync::watch::Receiver<()>,
) -> Response<Body> {
    let mut link = shared.hub.connect_as(phone);
    let desk = Arc::clone(&shared.desk);
    let hub = Arc::clone(&shared.hub);
    let (out, body) = mpsc::channel(1);
    tokio::spawn(async move {
        loop {
            tokio::select! {
                _ = out.closed() => break,
                _ = ended.changed() => break,
                frame = link.frames.recv() => {
                    let Some(frame) = frame else { break };
                    if out.send(Bytes::copy_from_slice(&frame)).await.is_err() {
                        break;
                    }
                }
            }
        }
        // PH4: a phone that closes, locks or drops gives the Terminal back its size; one that has
        // connected again keeps its view, which its page opens again.
        if link.leave() {
            // PH17: an iPhone's dropped stream is often gone before its new one opens.
            tokio::time::sleep(RECONNECT_GRACE).await;
            if !hub.is_connected(phone) {
                desk.close(phone).await;
            }
        }
    });
    let mut response = Response::new(Frames(body).boxed());
    response.headers_mut().insert(
        header::CONTENT_TYPE,
        HeaderValue::from_static("text/event-stream"),
    );
    response
}
