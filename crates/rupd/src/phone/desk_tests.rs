use std::collections::HashMap;
use std::sync::Arc;

use async_trait::async_trait;
use contracts::agent::RailNode;
use parking_lot::Mutex;
use rpc::RpcError;
use serde_json::json;

use super::access::{Access, Clock};
use super::desk::{Desk, Refusal, Seam, key_bytes};
use super::hub::{Encode, Hub, Out, Source};

#[derive(Default)]
pub(super) struct Fake {
    pub(super) nodes: Mutex<Vec<RailNode>>,
    sizes: Mutex<HashMap<String, (u16, u16)>>,
    pub(super) screens: Mutex<HashMap<String, (u64, Vec<u8>)>>,
    pub(super) writes: Mutex<Vec<(String, Vec<u8>)>>,
    pub(super) started: Mutex<Vec<String>>,
    resizes: Mutex<Vec<(u16, u16)>>,
}

pub(super) fn node(id: &str, kind: &str, since: i64, revision: &str) -> RailNode {
    serde_json::from_value(json!({
        "id": id, "kind": "agent", "name": format!("Name {id}"), "parent": null, "order": 0,
        "status": {"kind": kind, "label": format!("{kind} label"), "since": since, "finished": "0"},
        "attempt": "1", "status_revision": revision,
        "terminal_id": format!("t-{id}"), "worktree": null, "can_resume": false, "yolo": false,
        "channel": null, "stray": [], "model": null, "effort": null, "work": null, "auto": false
    }))
    .unwrap()
}

impl Fake {
    pub(super) fn put(&self, node: RailNode) {
        let mut nodes = self.nodes.lock();
        nodes.retain(|n| n.id != node.id);
        self.sizes
            .lock()
            .entry(node.terminal_id().unwrap())
            .or_insert((120, 40));
        nodes.push(node);
    }

    pub(super) fn sizes_of(&self, terminal: &str) -> (u16, u16) {
        self.size_of(terminal)
    }

    pub(super) fn size_of(&self, terminal: &str) -> (u16, u16) {
        self.sizes.lock()[terminal]
    }
}

#[async_trait]
impl Seam for Fake {
    async fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        Ok(self.nodes.lock().clone())
    }

    async fn write(&self, terminal: &str, bytes: &[u8]) -> Result<(), RpcError> {
        self.writes
            .lock()
            .push((terminal.to_owned(), bytes.to_vec()));
        Ok(())
    }

    async fn size(&self, terminal: &str) -> Result<(u16, u16), RpcError> {
        Ok(self.size_of(terminal))
    }

    async fn resize(&self, terminal: &str, cols: u16, rows: u16) -> Result<(), RpcError> {
        self.sizes.lock().insert(terminal.to_owned(), (cols, rows));
        self.resizes.lock().push((cols, rows));
        Ok(())
    }

    async fn snapshot(&self, terminal: &str) -> Result<contracts::terminal::Snapshot, RpcError> {
        let (cols, rows) = self.size_of(terminal);
        let (after, data) = self
            .screens
            .lock()
            .get(terminal)
            .cloned()
            .unwrap_or_default();
        Ok(contracts::terminal::Snapshot {
            cols,
            rows,
            after,
            data: base64::Engine::encode(&base64::engine::general_purpose::STANDARD, data),
            pictures: None,
        })
    }

    async fn start(&self, prompt: &str) -> Result<RailNode, RpcError> {
        self.started.lock().push(prompt.to_owned());
        let made = node("new", "working", 0, "1");
        self.put(made.clone());
        Ok(made)
    }
}

#[derive(Default)]
pub(super) struct Quiet {
    pub(super) outs: Mutex<Vec<Out>>,
}

impl Encode for Quiet {
    fn list(&self, change: &serde_json::Value) -> Vec<u8> {
        change.to_string().into_bytes()
    }

    fn output(&self, _: &str, bytes: &[u8]) -> Vec<u8> {
        bytes.to_vec()
    }
}

impl Source for Quiet {
    fn open(&self, _: &str, out: Out) -> Option<Box<dyn Send>> {
        self.outs.lock().push(out);
        Some(Box::new(()))
    }
}

pub(super) struct World {
    pub(super) fake: Arc<Fake>,
    pub(super) desk: Arc<Desk>,
    pub(super) hub: Arc<Hub>,
    quiet: Arc<Quiet>,
    access: Arc<Access>,
}

pub(super) fn world(hidden: &'static [&'static str]) -> World {
    let fake = Arc::new(Fake::default());
    let quiet = Arc::new(Quiet::default());
    let hub = Hub::new(quiet.clone(), quiet.clone());
    let access = Arc::new(Access::new(Clock::new()));
    let desk = Desk::new(
        "Home",
        fake.clone(),
        Arc::clone(&hub),
        Arc::clone(&access),
        Arc::new(move |id| hidden.contains(&id)),
    );
    World {
        fake,
        desk,
        hub,
        quiet,
        access,
    }
}

fn names(listing: &super::desk::Listing) -> Vec<&str> {
    listing.projects[0]
        .waiting
        .iter()
        .map(|row| row.id.as_str())
        .collect()
}

#[tokio::test]
async fn ph3_lists_needs_you_by_project_longest_wait_first() {
    let w = world(&[]);
    w.fake.put(node("late", "needs-you", 9_000, "1"));
    w.fake.put(node("early", "needs-you", 1_000, "1"));
    w.fake.put(node("busy", "working", 500, "1"));
    let listing = w.desk.list(10_000).await.unwrap();
    assert_eq!(names(&listing), ["early", "late"]);
    let row = &listing.projects[0].waiting[0];
    assert_eq!(
        (row.name.as_str(), row.label.as_str(), row.waited_ms),
        ("Name early", "needs-you label", 9_000)
    );
    assert_eq!(listing.projects[0].project, "Home");
}

#[tokio::test]
async fn ph3_an_agent_appears_and_leaves_without_a_reload() {
    let w = world(&[]);
    assert!(names(&w.desk.list(0).await.unwrap()).is_empty());
    w.fake.put(node("a", "needs-you", 1, "1"));
    assert_eq!(names(&w.desk.list(0).await.unwrap()), ["a"]);
    w.fake.put(node("a", "working", 2, "2"));
    assert!(names(&w.desk.list(0).await.unwrap()).is_empty());
}

#[tokio::test]
async fn ph3_the_empty_view_counts_working_agents_without_hidden_nodes() {
    let w = world(&["secret"]);
    w.fake.put(node("one", "working", 1, "1"));
    w.fake.put(node("two", "working", 1, "1"));
    w.fake.put(node("secret", "working", 1, "1"));
    w.fake.put(node("secret-wait", "needs-you", 1, "1"));
    let listing = w.desk.list(5).await.unwrap();
    assert_eq!(listing.projects[0].working, 2);
    assert_eq!(names(&listing), ["secret-wait"]);
    w.fake.put(node("one", "needs-you", 1, "2"));
    let _link = w.hub.connect_as(1);
    w.desk.open(1, "one", 40, 20).await.unwrap();
    w.desk.write(1, b"y").await.unwrap();
    let listing = w.desk.list(5).await.unwrap();
    assert_eq!(listing.last_answer.unwrap().name, "Name one");
}

async fn connected(w: &World, phone: u32) -> super::hub::Link {
    w.hub.connect_as(phone)
}

#[tokio::test]
async fn ph4_a_tap_streams_the_terminal_bytes() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    let mut link = connected(&w, 1).await;
    assert_eq!(w.desk.open(1, "a", 50, 30).await.unwrap(), "t-a");
    let out = Arc::clone(&w.quiet.outs.lock()[0]);
    out(0, b"hello");
    assert_eq!(link.frames.try_recv().unwrap().as_ref(), b"hello");
}

#[tokio::test]
async fn ph4_a_terminal_with_no_new_output_opens_on_its_current_screen() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    w.fake
        .screens
        .lock()
        .insert("t-a".into(), (10, b"prompt> ".to_vec()));
    let mut link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    assert_eq!(link.frames.try_recv().unwrap().as_ref(), b"prompt> ");
    let out = Arc::clone(&w.quiet.outs.lock()[0]);
    out(10, b"next");
    assert_eq!(link.frames.try_recv().unwrap().as_ref(), b"next");
}

#[tokio::test]
async fn ph4_output_the_screen_already_covers_is_not_sent_again() {
    let w = world(&[]);
    let mut link = connected(&w, 1).await;
    assert!(w.hub.open(1, "t"));
    let out = Arc::clone(&w.quiet.outs.lock()[0]);
    out(0, b"old");
    out(8, b"xxyy");
    out(12, b"zz");
    w.hub.draw(1, "t", Some((10, b"SCREEN")));
    let mut frames = Vec::new();
    while let Ok(frame) = link.frames.try_recv() {
        frames.push(frame.to_vec());
    }
    assert_eq!(frames, [b"SCREEN".to_vec(), b"yy".to_vec(), b"zz".to_vec()]);
}

fn restarted(id: &str, terminal: &str) -> RailNode {
    let mut value = serde_json::to_value(node(id, "working", 2, "2")).unwrap();
    value["terminal_id"] = json!(terminal);
    serde_json::from_value(value).unwrap()
}

#[tokio::test]
async fn ph4_the_view_follows_an_agent_to_its_new_terminal() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    let mut link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    w.desk.follow_restarts().await;
    assert!(link.frames.try_recv().is_err(), "the Terminal is the same");

    w.fake.put(restarted("a", "t-a2"));
    w.desk.follow_restarts().await;
    let told = String::from_utf8(link.frames.try_recv().unwrap().to_vec()).unwrap();
    assert!(told.starts_with("event: moved"), "{told}");

    assert_eq!(w.desk.open(1, "a", 50, 30).await.unwrap(), "t-a2");
    w.desk.write(1, b"y").await.unwrap();
    assert_eq!(w.fake.writes.lock().last().unwrap().0, "t-a2");
    w.desk.follow_restarts().await;
    assert!(link.frames.try_recv().is_err(), "told once, not again");
}

#[tokio::test]
async fn ph4_the_terminal_takes_the_phones_size_while_open() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    let _link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    assert_eq!(w.fake.size_of("t-a"), (50, 30));
}

#[tokio::test]
async fn ph4_the_app_size_returns_within_five_seconds_of_close_lock_or_drop() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    for how in ["close", "drop"] {
        let link = connected(&w, 1).await;
        w.desk.open(1, "a", 50, 30).await.unwrap();
        assert_eq!(w.fake.size_of("t-a"), (50, 30));
        if how == "drop" {
            drop(link);
        }
        tokio::time::timeout(std::time::Duration::from_secs(5), w.desk.close(1))
            .await
            .unwrap();
        assert_eq!(w.fake.size_of("t-a"), (120, 40), "{how}");
    }
    let _first = connected(&w, 1).await;
    let _second = connected(&w, 2).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    w.desk.open(2, "a", 60, 20).await.unwrap();
    w.desk.close(1).await;
    assert_eq!(
        w.fake.size_of("t-a"),
        (60, 20),
        "another phone still has it"
    );
    w.desk.close(2).await;
    assert_eq!(
        w.fake.size_of("t-a"),
        (120, 40),
        "the App's size, not the first phone's"
    );
}

#[tokio::test]
async fn ph4_no_phone_leaves_app_sizes_unchanged() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    let _ = w.desk.list(0).await.unwrap();
    assert!(w.desk.open(1, "a", 50, 30).await.is_err(), "not connected");
    w.desk.close(1).await;
    assert_eq!(w.fake.size_of("t-a"), (120, 40));
}

#[tokio::test]
async fn ph4_the_terminal_has_the_size_of_the_latest_viewer() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    let _link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    w.desk.app_resized("t-a", 158, 46).await.unwrap();
    assert_eq!(w.fake.size_of("t-a"), (50, 30), "the phone keeps its size");
    w.desk.app_typed("t-a").await;
    assert_eq!(w.fake.size_of("t-a"), (158, 46), "the Mac typed");
    w.desk.open(1, "a", 50, 30).await.unwrap();
    assert_eq!(w.fake.size_of("t-a"), (50, 30), "the phone opened again");
    w.desk.app_typed("t-a").await;
    w.desk.write(1, b"y").await.unwrap();
    assert_eq!(w.fake.size_of("t-a"), (50, 30), "the phone typed");
    w.desk.app_resized("t-a", 100, 40).await.unwrap();
    w.desk.close(1).await;
    assert_eq!(
        w.fake.size_of("t-a"),
        (100, 40),
        "the last size the App wanted"
    );
}

#[tokio::test]
async fn ph4_a_phone_and_the_app_together_cause_no_resize_loop() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    let _link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    assert_eq!(*w.fake.resizes.lock(), [(50, 30)], "the phone's one resize");
    w.fake.resizes.lock().clear();
    for _ in 0..3 {
        w.desk.app_resized("t-a", 158, 46).await.unwrap();
    }
    assert!(
        w.fake.resizes.lock().is_empty(),
        "no PTY resize from the App"
    );
    w.desk.app_typed("t-a").await;
    w.desk.app_typed("t-a").await;
    assert_eq!(
        *w.fake.resizes.lock(),
        [(158, 46)],
        "one resize for the Mac"
    );
}

#[tokio::test]
async fn ph4_a_resize_with_no_phone_open_applies() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    w.desk.app_resized("t-a", 90, 33).await.unwrap();
    assert_eq!(w.fake.size_of("t-a"), (90, 33));
}

#[tokio::test]
async fn ph4_a_terminal_that_does_not_need_you_is_refused() {
    let w = world(&["hid"]);
    w.fake.put(node("busy", "working", 1, "1"));
    w.fake.put(node("hid", "needs-you", 1, "1"));
    let _link = connected(&w, 1).await;
    assert!(matches!(
        w.desk.open(1, "busy", 50, 30).await,
        Err(Refusal::NotAllowed)
    ));
    assert!(matches!(
        w.desk.open(1, "hid", 50, 30).await,
        Err(Refusal::Gone)
    ));
    assert_eq!(w.fake.size_of("t-busy"), (120, 40));
}

#[tokio::test]
async fn ph5_typed_text_reaches_the_terminal_as_terminal_write() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    assert!(matches!(w.desk.write(1, b"x").await, Err(Refusal::Gone)));
    let _link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    w.desk.write(1, "héllo".as_bytes()).await.unwrap();
    assert_eq!(
        *w.fake.writes.lock(),
        [("t-a".to_owned(), "héllo".as_bytes().to_vec())]
    );
}

#[test]
fn ph5_each_key_sends_its_bytes() {
    let sent: Vec<&[u8]> = [
        "Esc", "Tab", "Up", "Down", "Left", "Right", "Ctrl-C", "Enter",
    ]
    .into_iter()
    .map(|key| key_bytes(key).unwrap())
    .collect();
    assert_eq!(
        sent,
        [
            &b"\x1b"[..],
            b"\t",
            b"\x1b[A",
            b"\x1b[B",
            b"\x1b[D",
            b"\x1b[C",
            b"\x03",
            b"\r"
        ]
    );
    assert!(key_bytes("F13").is_none());
}

#[tokio::test]
async fn ph6_mark_done_clears_as_the_apps_does_and_sends_nothing() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    w.fake.put(node("b", "needs-you", 2, "1"));
    w.desk.mark_done("a").await.unwrap();
    assert_eq!(names(&w.desk.list(0).await.unwrap()), ["b"]);
    assert!(w.fake.writes.lock().is_empty());
    w.fake.put(node("a", "needs-you", 3, "2"));
    assert_eq!(
        names(&w.desk.list(0).await.unwrap()),
        ["b", "a"],
        "a new Status revision brings it back"
    );
    w.fake.put(node("b", "working", 4, "2"));
    assert!(matches!(
        w.desk.mark_done("b").await,
        Err(Refusal::NotAllowed)
    ));
}

#[tokio::test]
async fn ph6_undo_restores_the_row() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    w.desk.mark_done("a").await.unwrap();
    assert!(names(&w.desk.list(0).await.unwrap()).is_empty());
    w.desk.undo("a");
    assert_eq!(names(&w.desk.list(0).await.unwrap()), ["a"]);
}

#[tokio::test]
async fn ph6_after_an_answer_mark_done_becomes_next() {
    let w = world(&[]);
    w.fake.put(node("a", "needs-you", 1, "1"));
    w.fake.put(node("b", "needs-you", 2, "1"));
    let _link = connected(&w, 1).await;
    w.desk.open(1, "a", 50, 30).await.unwrap();
    w.desk.write(1, b"1").await.unwrap();
    w.fake.put(node("a", "working", 3, "2"));
    assert_eq!(names(&w.desk.list(0).await.unwrap()), ["b"]);
    w.desk.write(1, b"\r").await.unwrap();
    assert_eq!(
        w.desk.list(0).await.unwrap().last_answer.unwrap().name,
        "Name a"
    );
    w.desk.close(1).await;
    w.desk.open(1, "b", 50, 30).await.unwrap();
}

#[tokio::test]
async fn ph7_start_makes_a_root_agent_with_the_projects_model_and_effort() {
    let w = world(&[]);
    let _link = connected(&w, 1).await;
    assert!(matches!(
        w.desk.start(1, "Elsewhere", "hi", 50, 30).await,
        Err(Refusal::Gone)
    ));
    assert!(w.desk.start(1, "Home", "  ", 50, 30).await.is_err());
    assert!(w.fake.started.lock().is_empty());
    w.desk
        .start(1, "Home", "fix the build", 50, 30)
        .await
        .unwrap();
    assert_eq!(*w.fake.started.lock(), ["fix the build"]);
}

#[tokio::test]
async fn ph7_the_new_agent_opens_live_and_shows_on_the_rail() {
    let w = world(&[]);
    let _link = connected(&w, 1).await;
    let started = w.desk.start(1, "Home", "go", 50, 30).await.unwrap();
    assert_eq!(
        (
            started.id.as_str(),
            started.name.as_str(),
            started.terminal.as_str()
        ),
        ("new", "Name new", "t-new"),
        "the page titles the Terminal with the name it is sent"
    );
    assert_eq!(w.fake.size_of("t-new"), (50, 30));
    assert!(w.fake.nodes.lock().iter().any(|n| n.id == "new"));
    w.desk.close(1).await;
    w.desk.open(1, "new", 50, 30).await.unwrap();
    w.desk.close(1).await;
    let _other = connected(&w, 2).await;
    assert!(
        matches!(
            w.desk.open(2, "new", 50, 30).await,
            Err(Refusal::NotAllowed)
        ),
        "another phone did not start it and it needs nobody"
    );
}

#[tokio::test]
async fn ph8_a_kept_open_agent_the_phone_never_reopens_is_dropped() {
    let w = world(&[]);
    let code = w.access.issue_code();
    w.access.sign_in(&code, "iPhone");
    let id = w.access.phones()[0].id;
    let open = contracts::phone::PhoneOpen {
        agent: "a".into(),
        name: "a".into(),
    };
    w.access.set_open(id, Some(open));
    w.desk.drop_unviewed();
    assert_eq!(w.access.phones()[0].open, None);
}
