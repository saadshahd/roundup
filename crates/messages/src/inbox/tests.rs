use super::*;
use agents::claude_code::inbox::Entry;
use contracts::agent::NodeKind;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Default)]
pub(crate) struct BatchRail {
    pub nodes: Mutex<Vec<RailNode>>,
    pub reads: AtomicUsize,
    pub fail: AtomicBool,
    pub advance: Mutex<Option<(std::sync::Weak<Inner>, bool)>>,
}

#[async_trait]
impl Module for BatchRail {
    fn namespaces(&self) -> &'static [&'static str] {
        &["rail"]
    }
    async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
        assert_eq!(method, "rail.tree");
        self.reads.fetch_add(1, Ordering::SeqCst);
        if self.fail.load(Ordering::SeqCst) {
            return Err(RpcError::internal("read failed"));
        }
        if let Some((inner, generation)) = lock(&self.advance).take()
            && let Some(inner) = inner.upgrade()
        {
            let store = lock(&inner.store);
            if generation {
                store
                    .set_generation(
                        "m",
                        store::ReceiverState {
                            attempt: 2,
                            revision: 1,
                            closed_revision: -1,
                            closed: false,
                        },
                    )
                    .unwrap();
            } else {
                store.bind(1, (1, 2)).unwrap();
            }
        }
        Ok(serde_json::to_value(&*lock(&self.nodes)).unwrap())
    }
}

type Written = (u32, MessageKind, String, String);

#[derive(Default)]
pub(crate) struct BatchInbox {
    pub batches: Mutex<Vec<Vec<Written>>>,
    pub fail: AtomicBool,
    pub stale: AtomicBool,
    pub session: Mutex<Option<String>>,
}

#[async_trait]
impl NoteInbox for BatchInbox {
    async fn session(&self, _: &str) -> Option<String> {
        lock(&self.session).clone()
    }
    async fn check(&self, _: &str) -> Inbox {
        Inbox::Ok
    }
    fn fact_is_stale(&self, _: &str, _: &str) -> bool {
        self.stale.load(Ordering::SeqCst)
    }
    async fn write(&self, _: &str, notes: &[Entry]) -> Result<(), Inbox> {
        if self.fail.load(Ordering::SeqCst) {
            return Err(Inbox::Missing);
        }
        lock(&self.batches).push(
            notes
                .iter()
                .map(|n| (n.id, n.kind, n.from.clone(), n.text.clone()))
                .collect(),
        );
        Ok(())
    }
}

pub(crate) fn live(id: &str) -> RailNode {
    let mut node = crate::tests::node(
        id,
        NodeKind::Agent,
        false,
        Some(contracts::Status {
            kind: Kind::Working,
            label: String::new(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        }),
    );
    if let Some(door) = node.door_mut() {
        door.terminal_id = Some(format!("terminal-{id}"));
    }
    node
}

pub(crate) fn setup(path: &Path) -> (Messages, Arc<BatchRail>, Arc<BatchInbox>) {
    setup_at(path, Arc::new(|| 100_000))
}

pub(crate) fn setup_at(
    path: &Path,
    clock: Arc<dyn Fn() -> i64 + Send + Sync>,
) -> (Messages, Arc<BatchRail>, Arc<BatchInbox>) {
    let rail = Arc::new(BatchRail::default());
    lock(&rail.nodes).push(live("m"));
    let env = Env {
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
        clock,
        fault: Arc::new(|_| Ok(())),
    };
    let messages = Messages::open_with(path, Bus::new(), rail.clone(), env).unwrap();
    messages.listen();
    let inbox = Arc::new(BatchInbox::default());
    messages.set_inbox(inbox.clone());
    lock(&messages.inner.store)
        .set_generation(
            "m",
            store::ReceiverState {
                attempt: 1,
                revision: 2,
                closed_revision: -1,
                closed: false,
            },
        )
        .unwrap();
    (messages, rail, inbox)
}

struct TwoDoors;

#[async_trait]
impl NoteInbox for TwoDoors {
    async fn check(&self, _: &str) -> Inbox {
        Inbox::Ok
    }
    fn open_jobs(
        &self,
        _: &str,
        _: &dyn Fn(&str) -> Result<Vec<String>, RpcError>,
    ) -> Vec<(String, String, String)> {
        ["a-job", "b-job"]
            .map(|id| (id.to_owned(), id.to_uppercase(), "1".to_owned()))
            .to_vec()
    }
    fn in_reach(&self, door: &str, job: &str) -> bool {
        job.starts_with(&door[..1])
    }
    async fn write(&self, _: &str, _: &[Entry]) -> Result<(), Inbox> {
        Ok(())
    }
}

#[test]
fn dcr3_open_jobs_note_leaves_out_another_workstream() {
    let dir = tempfile::tempdir().unwrap();
    let env = Env {
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
        clock: Arc::new(|| 100_000),
        fault: Arc::new(|_| Ok(())),
    };
    let messages =
        Messages::open_with(dir.path(), Bus::new(), Arc::new(BatchRail::default()), env).unwrap();
    messages.set_inbox(Arc::new(TwoDoors));
    let note = open_job_snapshot(&messages.inner, "a-door", (1, 2)).unwrap();
    assert!(note.contains("a-job"));
    assert!(!note.contains("b-job") && !note.contains("B-JOB"));
    assert_eq!(open_job_snapshot(&messages.inner, "c-door", (1, 2)), None);
}

#[tokio::test(start_paused = true)]
async fn b5763b_identical_entries_write_once_and_close_the_repeat() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    let first = pending(&messages, &Actor::daemon(), "same note");
    let repeat = pending(&messages, &Actor::daemon(), "same note");
    assert!(
        send(
            &messages.inner,
            "m",
            (1, 2),
            Pick::Next,
            vec![first.clone(), repeat.clone()],
            Inbox::Ok
        )
        .await
        .unwrap()
        .went()
    );
    assert_eq!(lock(&inbox.batches)[0].len(), 1);
    let store = lock(&messages.inner.store);
    assert_eq!(
        store.get(first.id).unwrap().unwrap().status,
        MessageStatus::Pending
    );
    let closed = store.get(repeat.id).unwrap().unwrap();
    assert_eq!(closed.status, MessageStatus::Delivered);
    assert!(
        serde_json::to_string(&closed.reason)
            .unwrap()
            .contains("repeat")
    );
    assert!(!store.in_flight(repeat.id).unwrap());
}

#[tokio::test(start_paused = true)]
async fn b5763c_reopen_closes_a_known_inflight_repeat_without_a_write() {
    let dir = tempfile::tempdir().unwrap();
    let repeat;
    {
        let (messages, _, _) = setup(dir.path());
        let first = pending(&messages, &Actor::daemon(), "same note");
        send(
            &messages.inner,
            "m",
            (1, 2),
            Pick::Next,
            vec![first.clone()],
            Inbox::Ok,
        )
        .await
        .unwrap();
        messages.confirm_inbox("m", &[first.id]);
        repeat = pending(&messages, &Actor::daemon(), "same note");
        lock(&messages.inner.store)
            .record_flight(repeat.id, repeat.id)
            .unwrap();
    }
    let (messages, _, inbox) = setup(dir.path());
    let mut events = messages.inner.bus.subscribe();
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![repeat.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    assert!(lock(&inbox.batches).is_empty());
    assert_eq!(
        lock(&messages.inner.store)
            .get(repeat.id)
            .unwrap()
            .unwrap()
            .reason,
        Some(Reason::InboxRepeat)
    );
    assert!(!lock(&messages.inner.store).in_flight(repeat.id).unwrap());
    messages.confirm_inbox("m", &[repeat.id, repeat.id]);
    let mut delivered = 0;
    while let Ok(event) = events.try_recv() {
        if matches!(event.data, EventData::MessageDelivered(_)) {
            delivered += 1;
        }
    }
    assert_eq!(delivered, 1);
}

#[tokio::test(start_paused = true)]
async fn b5763e_a_new_attempt_of_the_session_takes_an_equal_entry() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox) = setup(dir.path());
    *lock(&inbox.session) = Some("same-session".into());
    let first = pending(&messages, &Actor::user(), "go on");
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![first.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    messages.confirm_inbox("m", &[first.id]);

    lock(&rail.nodes)[0].door_mut().unwrap().attempt = contracts::agent::Ordinal::parse("2");
    lock(&messages.inner.store)
        .set_generation(
            "m",
            store::ReceiverState {
                attempt: 2,
                revision: 2,
                closed_revision: -1,
                closed: false,
            },
        )
        .unwrap();
    let again = pending(&messages, &Actor::user(), "go on");
    lock(&messages.inner.store).bind(again.id, (2, 1)).unwrap();
    send(
        &messages.inner,
        "m",
        (2, 2),
        Pick::Next,
        vec![again.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();

    let written: Vec<u32> = lock(&inbox.batches).iter().flatten().map(|w| w.0).collect();
    assert_eq!(written, [first.id, again.id]);
}

#[tokio::test(start_paused = true)]
async fn b5763b_quiet_digest_repeat_closes_after_the_vendor_window() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    let body = crate::digest::push_body(&contracts::agent::DigestEntry {
        name: "child".into(),
        kind: Kind::Working,
        earlier: Vec::new(),
        answered: false,
        last: "new work".into(),
        todos: 1,
        link: None,
        pads: vec![],
    });
    let first = pending(&messages, &Actor::daemon(), &body);
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![first.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    messages.confirm_inbox("m", &[first.id]);
    tokio::time::advance(std::time::Duration::from_secs(31)).await;
    let repeat = pending(&messages, &Actor::daemon(), &body);
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![repeat.clone()],
        Inbox::Missing,
    )
    .await
    .unwrap();
    assert_eq!(
        lock(&messages.inner.store)
            .get(repeat.id)
            .unwrap()
            .unwrap()
            .status,
        MessageStatus::Pending
    );
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![repeat.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    assert_eq!(lock(&inbox.batches).len(), 1);
    assert_eq!(
        lock(&messages.inner.store)
            .get(repeat.id)
            .unwrap()
            .unwrap()
            .reason,
        Some(Reason::InboxRepeat)
    );
}

fn agent(id: &str) -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: id.into(),
        parent: None,
    }
}

pub(crate) fn pending(messages: &Messages, from: &Actor, body: &str) -> Message {
    pending_as(messages, from, body, &crate::pushes::Payload::Note)
}

pub(crate) fn pending_as(
    messages: &Messages,
    from: &Actor,
    body: &str,
    payload: &crate::pushes::Payload,
) -> Message {
    let at = (messages.inner.clock)();
    lock(&messages.inner.store)
        .insert(
            from,
            "m",
            MessageKind::Note,
            body,
            None,
            MessageStatus::Pending,
            None,
            at,
            (1, 1),
            payload,
        )
        .unwrap()
}

#[tokio::test(start_paused = true)]
async fn b5640c_one_sender_refresh_labels_the_whole_batch() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox) = setup(dir.path());
    let mut sender = live("a");
    sender.name = "before enqueue".into();
    lock(&rail.nodes).push(sender);
    let mut second = live("b");
    second.name = "second sender".into();
    lock(&rail.nodes).push(second);
    let actors = [
        agent("a"),
        agent("b"),
        Actor::user(),
        Actor::daemon(),
        Actor {
            kind: ActorKind::Ext,
            id: "extension".into(),
            parent: None,
        },
    ];
    let notes: Vec<_> = (0..32)
        .map(|i| {
            lock(&messages.inner.store)
                .insert(
                    &actors[i % actors.len()],
                    "m",
                    if i % 3 == 0 {
                        MessageKind::Question
                    } else {
                        MessageKind::Note
                    },
                    &format!("text-{i}"),
                    None,
                    MessageStatus::Pending,
                    None,
                    0,
                    (1, 1),
                    &crate::pushes::Payload::Note,
                )
                .unwrap()
        })
        .collect();
    lock(&rail.nodes)[1].name = "renamed".into();
    rail.reads.store(0, Ordering::SeqCst);
    assert!(
        send(
            &messages.inner,
            "m",
            (1, 2),
            Pick::Next,
            notes.clone(),
            Inbox::Ok
        )
        .await
        .unwrap()
        .went()
    );
    assert_eq!(rail.reads.load(Ordering::SeqCst), 1);
    let expected: Vec<_> = notes
        .iter()
        .enumerate()
        .map(|(i, m)| {
            (
                m.id,
                m.kind,
                match i % actors.len() {
                    0 => "renamed".into(),
                    1 => "second sender".into(),
                    _ => actors[i % actors.len()].id.clone(),
                },
                m.body.clone(),
            )
        })
        .collect();
    assert_eq!(*lock(&inbox.batches), vec![expected]);
    let note = pending(&messages, &Actor::user(), "no Agent");
    rail.reads.store(0, Ordering::SeqCst);
    assert!(
        send(
            &messages.inner,
            "m",
            (1, 2),
            Pick::Next,
            vec![note],
            Inbox::Ok
        )
        .await
        .unwrap()
        .went()
    );
    assert_eq!(rail.reads.load(Ordering::SeqCst), 0);
}

#[tokio::test(start_paused = true)]
async fn b5640c_sender_names_survive_removal_and_reopen() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (messages, rail, _) = setup(dir.path());
        let mut sender = live("a");
        sender.name = "first".into();
        lock(&rail.nodes).push(sender);
        observe_rail_nodes(&messages.inner).await.unwrap();
        let mut removed = live("b");
        removed.name = "removed original".into();
        lock(&rail.nodes).push(removed);
        lock(&rail.nodes)[1].name = "last observed".into();
        observe_rail_nodes(&messages.inner).await.unwrap();
    }
    let (messages, _, inbox) = setup(dir.path());
    let notes = vec![
        pending(&messages, &agent("a"), "known"),
        pending(&messages, &agent("b"), "removed"),
        pending(&messages, &agent("missing-id"), "unknown"),
    ];
    assert!(
        send(&messages.inner, "m", (1, 2), Pick::Next, notes, Inbox::Ok)
            .await
            .unwrap()
            .went()
    );
    let batches = lock(&inbox.batches);
    assert_eq!(batches[0][0].2, "last observed");
    assert_eq!(batches[0][1].2, "removed original");
    assert_eq!(batches[0][2].2, "an Agent that is gone");
    assert_eq!(
        lock(&messages.inner.store).sender_name("a").unwrap(),
        "last observed"
    );
}

#[tokio::test(start_paused = true)]
async fn b5640e_failed_or_stale_preparation_keeps_pending_identity() {
    for failure in ["read", "write", "generation", "binding"] {
        let dir = tempfile::tempdir().unwrap();
        let (messages, rail, inbox) = setup(dir.path());
        let note = pending(&messages, &agent("a"), failure);
        rail.fail.store(failure == "read", Ordering::SeqCst);
        inbox.fail.store(failure == "write", Ordering::SeqCst);
        if matches!(failure, "generation" | "binding") {
            *lock(&rail.advance) = Some((Arc::downgrade(&messages.inner), failure == "generation"));
        }
        send(
            &messages.inner,
            "m",
            (1, 2),
            Pick::Next,
            vec![note.clone()],
            Inbox::Ok,
        )
        .await
        .unwrap();
        assert!(lock(&inbox.batches).is_empty());
        assert!(!lock(&messages.inner.store).in_flight(note.id).unwrap());
        assert_eq!(
            lock(&messages.inner.store)
                .get(note.id)
                .unwrap()
                .unwrap()
                .status,
            MessageStatus::Pending
        );
        rail.fail.store(false, Ordering::SeqCst);
        inbox.fail.store(false, Ordering::SeqCst);
        if matches!(failure, "generation" | "binding") {
            assert!(
                !send(
                    &messages.inner,
                    "m",
                    (1, 2),
                    Pick::Next,
                    vec![note],
                    Inbox::Ok
                )
                .await
                .unwrap()
                .went()
            );
        } else {
            assert!(
                send(
                    &messages.inner,
                    "m",
                    (1, 2),
                    Pick::Next,
                    vec![note.clone()],
                    Inbox::Ok
                )
                .await
                .unwrap()
                .went()
            );
            assert_eq!(lock(&inbox.batches)[0][0].0, note.id);
            assert!(lock(&messages.inner.store).in_flight(note.id).unwrap());
        }
    }
}

#[tokio::test(start_paused = true)]
async fn dtc6_passive_notes_wait_and_ride_the_next_note() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    let mut rows: Vec<Message> = [
        "[settled] at rest",
        "[stopped] no report",
        "[compacted] done",
    ]
    .iter()
    .map(|body| pending(&messages, &Actor::daemon(), body))
    .collect();
    let go = |notes: Vec<Message>| send(&messages.inner, "m", (1, 2), Pick::Next, notes, Inbox::Ok);
    go(rows.clone()).await.unwrap();
    assert!(lock(&inbox.batches).is_empty());
    rows.push(pending(&messages, &Actor::daemon(), "[ended] c ended"));
    go(rows.clone()).await.unwrap();
    let batches = lock(&inbox.batches);
    assert_eq!(batches.len(), 1);
    let ids: Vec<u32> = rows.iter().map(|m| m.id).collect();
    assert_eq!(batches[0].iter().map(|e| e.0).collect::<Vec<_>>(), ids);
}

#[tokio::test(start_paused = true)]
async fn dtc6_stalled_return_and_ended_notes_are_written_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    for (n, body) in ["[stalled] c", "[return] c", "[ended] c", "[wake] c"]
        .iter()
        .enumerate()
    {
        let note = pending(&messages, &Actor::daemon(), body);
        send(
            &messages.inner,
            "m",
            (1, 2),
            Pick::Next,
            vec![note],
            Inbox::Ok,
        )
        .await
        .unwrap();
        assert_eq!(lock(&inbox.batches).len(), n + 1, "{body}");
    }
}

async fn dsg7_deliver(tag: &str, stale: bool) -> (usize, MessageStatus) {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    inbox.stale.store(stale, Ordering::SeqCst);
    let note = pending(&messages, &Actor::daemon(), &format!("{tag} c is gone"));
    let id = note.id;
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![note],
        Inbox::Ok,
    )
    .await
    .unwrap();
    let status = lock(&messages.inner.store).get(id).unwrap().unwrap().status;
    let written = lock(&inbox.batches).len();
    (written, status)
}

#[tokio::test(start_paused = true)]
async fn dsg7_a_queued_ended_note_for_a_working_agent_is_dropped_at_delivery() {
    let (written, status) = dsg7_deliver("[ended]", true).await;
    assert_eq!(written, 0);
    assert_eq!(status, MessageStatus::Dropped);
}

#[tokio::test(start_paused = true)]
async fn dsg7_a_queued_stalled_note_for_a_working_agent_is_dropped_at_delivery() {
    let (written, status) = dsg7_deliver("[stalled]", true).await;
    assert_eq!(written, 0);
    assert_eq!(status, MessageStatus::Dropped);
}

#[tokio::test(start_paused = true)]
async fn dsg7_a_note_for_an_agent_still_ended_is_delivered_once() {
    let (written, status) = dsg7_deliver("[ended]", false).await;
    assert_eq!(written, 1);
    assert_ne!(status, MessageStatus::Dropped);
}

#[tokio::test(start_paused = true)]
async fn b39c_a_receipt_whose_store_write_fails_is_confirmed_by_a_later_pass() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    let note = pending(&messages, &Actor::daemon(), "note");
    send(
        &messages.inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![note.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    let writes = |on: bool| {
        lock(&messages.inner.store)
            .db
            .pragma_update(None, "query_only", on)
            .unwrap();
    };
    let status = || {
        lock(&messages.inner.store)
            .get(note.id)
            .unwrap()
            .unwrap()
            .status
    };

    writes(true);
    messages.confirm_inbox("m", &[note.id]);
    assert!(messages.clock_pass().await.is_some(), "a pass is owed");
    assert_eq!(status(), MessageStatus::Pending);

    writes(false);
    let mut events = messages.inner.bus.subscribe();
    messages.clock_pass().await;
    assert_eq!(status(), MessageStatus::Delivered);
    assert!(matches!(
        events.try_recv().unwrap().data,
        EventData::MessageDelivered(_)
    ));
    assert_eq!(lock(&inbox.batches).len(), 1, "written once");
    assert_eq!(messages.clock_pass().await, None, "nothing more is owed");
}

#[test]
fn drl11082b_a_restart_that_loses_no_child_writes_no_such_line() {
    let job = ("7".to_owned(), "build".to_owned(), "1".to_owned());
    let note = super::snapshot_sections(vec![job], Vec::new()).unwrap();
    assert!(note.contains("- 7 build (attempt 1)"), "{note}");
    assert!(!note.contains("programs not reattached"), "{note}");
}
