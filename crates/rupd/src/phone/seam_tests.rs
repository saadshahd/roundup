use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::time::Duration;

use async_trait::async_trait;
use contracts::{Actor, EventData};
use rpc::Bus;
use rpc::RpcError;
use serde_json::json;

use super::access::{Access, Clock, Ranges, SignIn};
use super::desk::{Desk, Hidden, Others, Project, Seam as DeskSeam};
use super::desk_tests::{Fake, Quiet, node};
use super::hub::Hub;
use super::{Flags, Phone, wire};

struct Seam {
    phone: Phone,
    fake: Arc<Fake>,
    hub: Arc<Hub>,
    quiet: Arc<Quiet>,
    flags: Arc<Flags>,
    changes: Arc<AtomicUsize>,
}

fn seam(dir: &std::path::Path) -> Seam {
    let fake = Arc::new(Fake::default());
    let quiet = Arc::new(Quiet::default());
    let hub = Hub::new(quiet.clone(), quiet.clone());
    let access = Arc::new(Access::new(Clock::new()));
    let changes = Arc::new(AtomicUsize::new(0));
    let counted = Arc::clone(&changes);
    access.on_change(Arc::new(move || {
        counted.fetch_add(1, Ordering::SeqCst);
    }));
    let flags = Arc::new(Flags::open(&dir.join("hidden")));
    let hidden: Hidden = {
        let (flags, fake) = (Arc::clone(&flags), Arc::clone(&fake));
        Arc::new(move |id| flags.covers(&fake.nodes.lock(), id))
    };
    let desk = Desk::new(
        "Home",
        fake.clone(),
        Arc::clone(&hub),
        Arc::clone(&access),
        hidden,
    );
    let feed: super::Feed = Arc::new(|_| super::Aborting(tokio::spawn(async {})));
    let phone = Phone::with_access(
        dir,
        ([127, 0, 0, 1], 0).into(),
        Ranges::private(),
        access,
        hub.clone(),
        desk,
        Arc::clone(&flags),
        feed,
    );
    Seam {
        phone,
        fake,
        hub,
        quiet,
        flags,
        changes,
    }
}

fn signed_in(seam: &Seam) -> u32 {
    signed_in_to(&seam.phone)
}

fn signed_in_to(phone: &Phone) -> u32 {
    let access = phone.access();
    let SignIn::Granted(token) = access.sign_in(&access.issue_code(), "iPhone") else {
        panic!("a fresh code signs in");
    };
    access.session(&token).unwrap().0
}

fn under(id: &str, parent: &str) -> contracts::agent::RailNode {
    let mut child = node(id, "needs-you", 1, "1");
    child.parent = Some(parent.into());
    child
}

fn frame(link: &mut super::hub::Link) -> String {
    String::from_utf8(link.frames.try_recv().unwrap().to_vec()).unwrap()
}

#[tokio::test]
async fn ph8_disconnect_phone_closes_the_view_within_a_second() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    s.fake.put(node("a", "needs-you", 1, "1"));
    let id = signed_in(&s);
    let mut link = s.hub.connect_as(id);
    s.phone.parts.desk.open(id, "a", 50, 30).await.unwrap();
    assert_eq!(s.phone.looking()[0].agent, "a");
    assert_eq!(s.phone.looking()[0].name, "iPhone");

    let ended = tokio::time::timeout(Duration::from_secs(1), s.phone.disconnect(id)).await;
    assert!(ended.unwrap());

    assert!(frame(&mut link).contains("The Mac ended this session"));
    assert!(s.phone.looking().is_empty());
    assert_eq!(s.fake.sizes_of("t-a"), (120, 40), "the App's size returns");
    assert_eq!(s.phone.access().phones().len(), 1, "still signed in");
    assert!(!s.phone.disconnect(99).await);
}

#[tokio::test]
async fn ph8_the_mark_goes_when_the_phone_leaves() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    s.fake.put(node("a", "needs-you", 1, "1"));
    let id = signed_in(&s);
    let _link = s.hub.connect_as(id);
    let before = s.changes.load(Ordering::SeqCst);
    s.phone.parts.desk.open(id, "a", 50, 30).await.unwrap();
    assert_eq!(s.phone.looking().len(), 1);
    assert!(s.changes.load(Ordering::SeqCst) > before, "the App is told");
    let before = s.changes.load(Ordering::SeqCst);
    s.phone.parts.desk.close(id).await;
    assert!(s.phone.looking().is_empty());
    assert!(s.changes.load(Ordering::SeqCst) > before, "the App is told");
}

#[tokio::test]
async fn ph9_a_hidden_node_and_its_children_send_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    s.fake.put(node("w", "working", 1, "1"));
    s.fake.put(under("c", "w"));
    s.fake.put(node("open", "needs-you", 1, "1"));
    s.phone.set_hidden("w", true).await.unwrap();

    let id = signed_in(&s);
    let mut link = s.hub.connect_as(id);
    let listing = s.phone.parts.desk.list(5).await.unwrap();
    let ids: Vec<&str> = listing.projects[0]
        .waiting
        .iter()
        .map(|row| row.id.as_str())
        .collect();
    assert_eq!(ids, ["open"]);
    assert_eq!(listing.projects[0].working, 0);
    assert!(s.phone.parts.desk.open(id, "c", 50, 30).await.is_err());
    assert!(s.quiet.outs.lock().is_empty(), "no Terminal was subscribed");

    let bus = Bus::new();
    let feed = wire::status_feed(bus.clone(), {
        let (flags, fake) = (Arc::clone(&s.flags), Arc::clone(&s.fake));
        Arc::new(move |id| flags.covers(&fake.nodes.lock(), id))
    });
    let _feed = feed(Arc::clone(&s.hub));
    for node in ["c", "open"] {
        let status = serde_json::from_value(json!({
            "id": node, "attempt": "1", "status_revision": "2",
            "status": {"kind": "needs-you", "label": "x", "since": 1, "finished": "0"}
        }))
        .unwrap();
        bus.emit(Actor::daemon(), EventData::AgentStatus(Box::new(status)));
    }
    tokio::time::sleep(Duration::from_millis(100)).await;
    let told = frame(&mut link);
    assert!(told.contains("open") && !told.contains("\"c\""), "{told}");
    assert!(
        link.frames.try_recv().is_err(),
        "nothing of the hidden node"
    );
}

#[tokio::test]
async fn ph9_a_phone_viewing_it_is_disconnected_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    s.fake.put(node("w", "working", 1, "1"));
    s.fake.put(under("c", "w"));
    let id = signed_in(&s);
    let mut link = s.hub.connect_as(id);
    s.phone.parts.desk.open(id, "c", 50, 30).await.unwrap();

    s.phone.set_hidden("w", true).await.unwrap();

    assert!(frame(&mut link).contains("The Mac ended this session"));
    assert!(s.phone.looking().is_empty());
    assert_eq!(s.fake.sizes_of("t-c"), (120, 40));
    assert_eq!(s.phone.hidden(), ["w"]);
    s.phone.set_hidden("w", false).await.unwrap();
    assert!(s.phone.hidden().is_empty());
}

#[tokio::test]
async fn ph9_the_choice_survives_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let before = seam(dir.path());
    before.fake.put(node("w", "working", 1, "1"));
    before.phone.set_hidden("w", true).await.unwrap();
    drop(before);

    let after = seam(dir.path());
    after.fake.put(node("w", "working", 1, "1"));
    after.fake.put(under("c", "w"));
    assert_eq!(after.phone.hidden(), ["w"]);
    assert!(after.flags.covers(&after.fake.nodes.lock(), "c"));
}

#[tokio::test]
async fn ph9_the_flag_is_set_and_kept_through_the_rpc_methods() {
    use crate::tests::{ask, daemon_in};
    let dir = tempfile::tempdir().unwrap();
    let first = daemon_in(dir.path());
    let line = |method: &str, params: serde_json::Value| {
        json!({"id": 1, "method": method, "params": params}).to_string()
    };
    let set = ask(
        &first,
        &line("phone.setHidden", json!({"node": "w", "on": true})),
    )
    .await;
    assert!(set.get("error").is_none(), "{set}");
    drop(first);
    let again = daemon_in(dir.path());
    let hidden = ask(&again, &line("phone.hidden", json!(null))).await;
    assert_eq!(hidden["result"], json!(["w"]));
    let state = ask(&again, &line("phone.state", json!(null))).await;
    assert_eq!(state["result"], json!({"on": false}));
}

struct Peer {
    fake: Arc<Fake>,
    flags: Flags,
}

#[async_trait]
impl DeskSeam for Peer {
    async fn tree(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        let tree = self.fake.tree().await?;
        Ok(tree
            .iter()
            .filter(|n| !self.flags.covers(&tree, &n.id))
            .cloned()
            .collect())
    }
    async fn write(&self, t: &str, b: &[u8]) -> Result<(), RpcError> {
        self.fake.write(t, b).await
    }
    async fn size(&self, t: &str) -> Result<(u16, u16), RpcError> {
        self.fake.size(t).await
    }
    async fn resize(&self, t: &str, c: u16, r: u16) -> Result<(), RpcError> {
        self.fake.resize(t, c, r).await
    }
    async fn snapshot(&self, t: &str) -> Result<contracts::terminal::Snapshot, RpcError> {
        self.fake.snapshot(t).await
    }
    async fn start(&self, p: &str) -> Result<contracts::agent::RailNode, RpcError> {
        self.fake.start(p).await
    }
}

struct Elsewhere(Arc<Peer>);

impl Others for Elsewhere {
    fn projects(&self) -> Vec<Project> {
        vec![Project {
            name: "A".into(),
            seam: self.0.clone(),
        }]
    }
}

#[tokio::test(start_paused = true)]
async fn ph15_flagging_an_agent_of_another_daemon_ends_the_phones_view() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    let peer = Arc::new(Peer {
        fake: Arc::new(Fake::default()),
        flags: Flags::open(&dir.path().join("peer-hidden")),
    });
    peer.fake.put(node("w", "needs-you", 1, "1"));
    let desk = Desk::among(
        "B",
        s.fake.clone(),
        Arc::new(Elsewhere(peer.clone())),
        Arc::clone(&s.hub),
        Arc::clone(s.phone.access()),
        Arc::new(|_| false),
    );
    let mut phone = s.phone;
    phone.parts.desk = desk;
    phone.turn_on().await.unwrap();

    let id = signed_in_to(&phone);
    let mut link = s.hub.connect_as(id);
    phone.parts.desk.open(id, "w", 50, 30).await.unwrap();
    peer.flags.set("w", true).unwrap();
    tokio::time::sleep(Duration::from_secs(1)).await;

    assert!(frame(&mut link).contains("The Mac ended this session"));
    assert!(phone.looking().is_empty());
}

#[tokio::test]
async fn ph15_a_flagged_node_of_another_daemon_leaves_the_list_and_sends_no_byte() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    let peer = Arc::new(Peer {
        fake: Arc::new(Fake::default()),
        flags: Flags::open(&dir.path().join("peer-hidden")),
    });
    peer.fake.put(node("w", "needs-you", 1, "1"));
    peer.fake.put(under("c", "w"));
    let desk = Desk::among(
        "B",
        s.fake.clone(),
        Arc::new(Elsewhere(peer.clone())),
        Arc::clone(&s.hub),
        Arc::clone(s.phone.access()),
        Arc::new(|_| false),
    );
    let id = signed_in(&s);
    let mut link = s.hub.connect_as(id);
    desk.open(id, "c", 50, 30).await.unwrap();
    peer.flags.set("w", true).unwrap();
    desk.end_hidden().await;

    let listing = desk.list(5).await.unwrap();
    assert!(listing.projects[1].waiting.is_empty());
    assert!(desk.open(id, "c", 50, 30).await.is_err());
    let _ended = frame(&mut link);
    s.quiet.outs.lock().iter().for_each(|out| out(0, b"late"));
    assert!(link.frames.try_recv().is_err(), "no byte after the flag");
}

async fn streamed(body: &mut super::serve::Body) -> String {
    use http_body_util::BodyExt;
    let mut text = String::new();
    while let Ok(Some(Ok(frame))) =
        tokio::time::timeout(Duration::from_millis(200), body.frame()).await
    {
        text.push_str(&String::from_utf8_lossy(
            &frame.into_data().unwrap_or_default(),
        ));
    }
    text
}

#[tokio::test]
async fn ph4_a_reconnect_keeps_the_open_terminal_and_draws_its_screen() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    s.fake.put(node("a", "needs-you", 1, "1"));
    s.fake
        .screens
        .lock()
        .insert("t-a".into(), (0, b"SCREEN".to_vec()));
    let id = signed_in(&s);
    let shared = super::serve::Shared {
        access: Arc::clone(s.phone.access()),
        ranges: Ranges::private(),
        hub: Arc::clone(&s.hub),
        desk: Arc::clone(&s.phone.parts.desk),
        certificate: Vec::new(),
    };
    let (_end, ended) = tokio::sync::watch::channel(());
    let first = super::serve::events(&shared, id, ended.clone()).into_body();
    s.phone.parts.desk.open(id, "a", 50, 30).await.unwrap();

    let mut second = super::serve::events(&shared, id, ended).into_body();
    drop(first);
    tokio::time::sleep(Duration::from_millis(100)).await;
    assert_eq!(s.phone.looking().len(), 1, "the old stream closed the view");

    s.fake.put(node("a", "working", 2, "2"));
    s.fake
        .screens
        .lock()
        .insert("t-a".into(), (0, b"SCREEN".to_vec()));
    s.phone.parts.desk.open(id, "a", 50, 30).await.unwrap();
    assert_eq!(streamed(&mut second).await, "SCREEN");
}

async fn dropped_phone(s: &Seam) -> (super::serve::Shared, u32) {
    s.fake.put(node("a", "needs-you", 1, "1"));
    let id = signed_in(s);
    let shared = super::serve::Shared {
        access: Arc::clone(s.phone.access()),
        ranges: Ranges::private(),
        hub: Arc::clone(&s.hub),
        desk: Arc::clone(&s.phone.parts.desk),
        certificate: Vec::new(),
    };
    let (_end, ended) = tokio::sync::watch::channel(());
    let first = super::serve::events(&shared, id, ended).into_body();
    s.phone.parts.desk.open(id, "a", 50, 30).await.unwrap();
    s.fake.put(node("a", "working", 2, "2"));
    drop(first);
    tokio::time::sleep(Duration::from_millis(100)).await;
    (shared, id)
}

#[tokio::test(start_paused = true)]
async fn ph17_a_reconnect_within_the_grace_reopens_the_stopped_agents_terminal() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    s.fake
        .screens
        .lock()
        .insert("t-a".into(), (0, b"SCREEN".to_vec()));
    let (shared, id) = dropped_phone(&s).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let (_end, ended) = tokio::sync::watch::channel(());
    let mut second = super::serve::events(&shared, id, ended).into_body();
    tokio::time::sleep(Duration::from_secs(5)).await;
    assert_eq!(s.phone.looking().len(), 1, "the view stayed open");
    s.phone.parts.desk.open(id, "a", 50, 30).await.unwrap();
    assert_eq!(streamed(&mut second).await, "SCREEN");
}

#[tokio::test(start_paused = true)]
async fn ph17_no_reconnect_closes_the_view_and_restores_the_size_within_five_seconds() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    let (_shared, _id) = dropped_phone(&s).await;
    assert_eq!(s.phone.looking().len(), 1, "inside the grace");
    tokio::time::sleep(Duration::from_secs(3)).await;
    assert!(s.phone.looking().is_empty());
    assert_eq!(s.fake.size_of("t-a"), (120, 40));
}

#[tokio::test(start_paused = true)]
async fn ph17_a_close_by_the_phone_has_no_grace() {
    let dir = tempfile::tempdir().unwrap();
    let s = seam(dir.path());
    let (_shared, id) = dropped_phone(&s).await;
    s.phone.parts.desk.close(id).await;
    assert!(s.phone.looking().is_empty());
}

#[test]
fn oe10_the_setting_for_views_holds_for_every_daemon_until_it_is_turned_off() {
    let dir = tempfile::tempdir().unwrap();
    let (one, other) = (seam(dir.path()), seam(dir.path()));
    let shared = dir.path().join(super::VIEWS);
    one.phone.set_views(false).unwrap();
    assert!(!shared.exists());
    one.phone.set_views(true).unwrap();
    assert!(shared.exists());
    other.phone.set_views(false).unwrap();
    assert!(!shared.exists());
}
