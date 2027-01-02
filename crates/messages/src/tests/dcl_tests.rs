use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use agents::claude_code::inbox::Entry;
use contracts::agent::Inbox;

use super::*;
use crate::failure;
use crate::inbox::tests::{BatchInbox, BatchRail, live, pending};
use crate::pushes::Payload;

#[derive(Default)]
struct Flaky {
    inner: BatchInbox,
    unreadable: AtomicBool,
}

#[async_trait::async_trait]
impl crate::NoteInbox for Flaky {
    async fn check(&self, _: &str) -> Inbox {
        Inbox::Ok
    }
    async fn previous(&self, _: &str) -> Result<Option<String>, Inbox> {
        if self.unreadable.load(Ordering::SeqCst) {
            Err(Inbox::Missing)
        } else {
            Ok(None)
        }
    }
    async fn write(&self, agent: &str, notes: &[Entry]) -> Result<(), Inbox> {
        self.inner.write(agent, notes).await
    }
}

fn open(dir: &std::path::Path) -> (Messages, Arc<BatchRail>, Arc<Flaky>, Arc<AtomicI64>) {
    let flaky = Arc::new(Flaky::default());
    let (messages, rail, now) = open_with(dir, flaky.clone());
    (messages, rail, flaky, now)
}

fn open_with<I: crate::NoteInbox + 'static>(
    dir: &std::path::Path,
    inbox: Arc<I>,
) -> (Messages, Arc<BatchRail>, Arc<AtomicI64>) {
    let rail = Arc::new(BatchRail::default());
    let mut node = live("m");
    node.door_mut().unwrap().status = Some(Status {
        kind: Kind::Idle,
        ..node.status().cloned().expect("live node has a Status")
    });
    lock(&rail.nodes).push(node);
    let now = Arc::new(AtomicI64::new(100_000));
    let clock = now.clone();
    let env = Env {
        touches: Arc::new(Touches::in_memory().unwrap()),
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        fault: Arc::new(|_| Ok(())),
    };
    let messages = Messages::open_with(dir, Bus::new(), rail.clone(), env).unwrap();
    messages.set_inbox(inbox);
    lock(&messages.inner.store)
        .set_generation(
            "m",
            crate::store::ReceiverState {
                attempt: 1,
                revision: 2,
                closed_revision: -1,
                closed: false,
            },
        )
        .unwrap();
    (messages, rail, now)
}

fn written(inbox: &Flaky) -> Vec<Vec<u32>> {
    lock(&inbox.inner.batches)
        .iter()
        .map(|batch| batch.iter().map(|w| w.0).collect())
        .collect()
}

#[tokio::test]
async fn dcl1_unreadable_transcript_exposes_delivery_failure() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox, _) = open(dir.path());
    let note = pending(&messages, &Actor::daemon(), "first");
    inbox.unreadable.store(true, Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert_eq!(messages.delivery_failure("m"), Some(failure::UNREADABLE));
    assert!(written(&inbox).is_empty());
    assert_eq!(
        lock(&messages.inner.store)
            .get(note.id)
            .unwrap()
            .unwrap()
            .status,
        MessageStatus::Pending
    );
}

#[tokio::test]
async fn dcl1_previous_read_and_write_errors_keep_original_pending_batch() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox, _) = open(dir.path());
    let a = pending(&messages, &Actor::daemon(), "first");
    let b = pending(&messages, &Actor::daemon(), "second");
    inbox.inner.fail.store(true, Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert_eq!(messages.delivery_failure("m"), Some(failure::WRITE_FAILED));
    inbox.inner.fail.store(false, Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert_eq!(written(&inbox), vec![vec![a.id, b.id]]);
    assert_eq!(messages.delivery_failure("m"), Some(failure::WRITE_FAILED));
    messages.confirm_inbox("m", &[a.id, b.id]);
    assert_eq!(messages.delivery_failure("m"), None);
}

#[tokio::test]
async fn dcl1_eligible_pending_deadline_recovers_without_a_new_event() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox, now) = open(dir.path());
    let note = pending(&messages, &Actor::daemon(), "first");
    inbox.unreadable.store(true, Ordering::SeqCst);
    let inner = &messages.inner;
    failure::sweep(inner).await;
    now.fetch_add(29_000, Ordering::SeqCst);
    failure::sweep(inner).await;
    assert_eq!(messages.delivery_failure("m"), None);
    let idle = lock(&rail.nodes)[0].clone();
    let mut busy = idle.clone();
    busy.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Working;
    lock(&rail.nodes)[0] = busy;
    failure::rail_changed(inner);
    now.fetch_add(60_000, Ordering::SeqCst);
    failure::sweep(inner).await;
    lock(&rail.nodes)[0] = idle;
    failure::rail_changed(inner);
    failure::sweep(inner).await;
    now.fetch_add(29_000, Ordering::SeqCst);
    failure::sweep(inner).await;
    assert_eq!(messages.delivery_failure("m"), None);
    now.fetch_add(1_000, Ordering::SeqCst);
    failure::sweep(inner).await;
    assert_eq!(messages.delivery_failure("m"), Some(failure::UNREADABLE));
    inbox.unreadable.store(false, Ordering::SeqCst);
    now.fetch_add(30_000, Ordering::SeqCst);
    failure::sweep(inner).await;
    assert_eq!(written(&inbox), vec![vec![note.id]]);
    messages.confirm_inbox("m", &[note.id]);
    assert_eq!(messages.delivery_failure("m"), None);
}

#[derive(Default)]
struct Gated {
    inner: BatchInbox,
    open: AtomicBool,
}

#[async_trait::async_trait]
impl crate::NoteInbox for Gated {
    async fn check(&self, _: &str) -> Inbox {
        Inbox::Ok
    }
    async fn admits(&self, _: &str, _: &Actor) -> bool {
        self.open.load(Ordering::SeqCst)
    }
    async fn write(&self, agent: &str, notes: &[Entry]) -> Result<(), Inbox> {
        self.inner.write(agent, notes).await
    }
}

#[tokio::test]
async fn u6260a_held_prompt_is_reported_to_its_sender() {
    let dir = tempfile::tempdir().unwrap();
    let gated = Arc::new(Gated::default());
    let (messages2, _, _) = open_with(dir.path(), gated.clone());
    let note = pending(&messages2, &Actor::daemon(), "please continue");
    let inner = &messages2.inner;
    crate::inbox::send(
        inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![note.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.status, MessageStatus::Pending);
    assert_eq!(seen.waiting.as_deref(), Some(failure::AWAITING_INPUT));
    assert_eq!(messages2.delivery_failure("m"), None);
    assert!(lock(&gated.inner.batches).is_empty());

    gated.open.store(true, Ordering::SeqCst);
    crate::inbox::send(
        inner,
        "m",
        (1, 2),
        Pick::Next,
        vec![note.clone()],
        Inbox::Ok,
    )
    .await
    .unwrap();
    assert_eq!(written_by(&gated), vec![vec![note.id]]);
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.waiting, None);
}

#[tokio::test]
async fn u6260a_a_reserved_restart_is_reported_and_a_settled_message_forgets_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, _) = open_with(dir.path(), Arc::new(Gated::default()));
    let inner = &messages.inner;
    let note = pending(&messages, &Actor::daemon(), "after the restart");
    lock(&inner.store)
        .reserve_restart("m", "restart", 1, None)
        .unwrap();
    crate::nudge(inner, "m").await;
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.waiting.as_deref(), Some(failure::RESTART_RESERVED));

    assert!(lock(&inner.store).drop_merged(note.id).unwrap());
    failure::forget_settled(inner).unwrap();
    assert!(lock(&inner.waiting).is_empty());
}

#[tokio::test]
async fn u6296a_a_message_to_a_busy_receiver_shows_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox, _) = open(dir.path());
    let inner = &messages.inner;
    let idle = lock(&rail.nodes)[0].clone();
    let mut busy = idle.clone();
    busy.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Working;
    lock(&rail.nodes)[0] = busy;
    let note = pending(&messages, &Actor::daemon(), "when you can");
    crate::nudge(inner, "m").await;
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.waiting.as_deref(), Some(failure::BUSY_WORKING));
    assert_eq!(messages.delivery_failure("m"), None);
    assert!(written(&inbox).is_empty());

    lock(&rail.nodes)[0] = idle;
    crate::nudge(inner, "m").await;
    assert_eq!(written(&inbox), vec![vec![note.id]]);
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.waiting, None);
    assert_eq!(messages.delivery_failure("m"), None);
}

#[tokio::test]
async fn u6296b_a_message_to_a_stopped_receiver_shows_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox, _) = open(dir.path());
    let inner = &messages.inner;
    let idle = lock(&rail.nodes)[0].clone();
    let mut stopped = idle.clone();
    let door = stopped.door_mut().unwrap();
    door.terminal_id = None;
    door.status.as_mut().unwrap().kind = Kind::Done;
    let mut stopped_idle = stopped.clone();
    let door = stopped_idle.door_mut().unwrap();
    door.has_conversation = true;
    let status = door.status.as_mut().unwrap();
    (status.kind, status.label) = (Kind::Idle, contracts::agent::STOPPED_LABEL.into());
    let mut busy = idle.clone();
    busy.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Working;
    let note = pending(&messages, &Actor::daemon(), "when you run again");
    let shown = || {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap().waiting
    };

    for (receiver, reason) in [
        (stopped, Some(failure::RECEIVER_STOPPED)),
        (stopped_idle, Some(failure::RECEIVER_STOPPED)),
        (busy, Some(failure::BUSY_WORKING)),
        (idle, None),
    ] {
        lock(&rail.nodes)[0] = receiver;
        crate::nudge(inner, "m").await;
        assert_eq!(shown().as_deref(), reason);
    }
    assert_eq!(written(&inbox), vec![vec![note.id]]);
}

#[tokio::test]
async fn b42a_a_wake_and_an_update_on_a_child_outlive_the_end_of_their_receiver() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, _, _) = open(dir.path());
    let inner = &messages.inner;
    let bound = lock(&inner.store).generation("m").unwrap().unwrap();
    let note = |body: &str, payload: Payload| {
        let (from, at) = (Actor::daemon(), (bound.attempt, bound.revision));
        let note = MessageKind::Note;
        let status = MessageStatus::Pending;
        lock(&inner.store)
            .insert(&from, "m", note, body, None, status, None, 0, at, &payload)
            .unwrap()
            .id
    };
    let wake = note(
        "[wake]\nb is idle",
        Payload::Wake {
            ids: vec!["b".into()],
        },
    );
    let update = note(
        "[digest] c is done",
        Payload::Digest {
            entries: Vec::new(),
            stands_for: 1,
            as_of: Vec::new(),
        },
    );
    let other = note("[settled] c", Payload::Note);

    let running = lock(&rail.nodes)[0].clone();
    {
        let mut nodes = lock(&rail.nodes);
        let door = nodes[0].door_mut().unwrap();
        door.terminal_id = None;
        door.status.as_mut().unwrap().kind = Kind::Error;
    }
    crate::on_status(inner, "m", "1", "9", Kind::Error).await;
    let status = |id: u32| lock(&inner.store).get(id).unwrap().unwrap().status;
    assert_eq!(
        [status(wake), status(update), status(other)],
        [
            MessageStatus::Pending,
            MessageStatus::Pending,
            MessageStatus::Dropped
        ]
    );

    let mut resumed = running;
    resumed.door_mut().unwrap().attempt = contracts::agent::Ordinal::parse("2");
    lock(&rail.nodes)[0] = resumed;
    crate::on_status(inner, "m", "2", "1", Kind::Working).await;
    for kept in [wake, update] {
        assert_eq!(status(kept), MessageStatus::Pending);
        assert_eq!(lock(&inner.store).bound(kept).unwrap().0, 2);
    }
}

#[tokio::test]
async fn u6404a_a_stopped_receiver_gets_its_message_under_a_hold_and_a_running_one_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox, _) = open(dir.path());
    let inner = &messages.inner;
    let idle = lock(&rail.nodes)[0].clone();
    let mut running = idle.clone();
    running.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Working;
    running.door_mut().unwrap().status.as_mut().unwrap().label = "working".into();
    lock(&rail.nodes)[0] = running.clone();
    let note = pending(&messages, &Actor::daemon(), "child is done");
    crate::nudge(inner, "m").await;
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.waiting.as_deref(), Some(failure::BUSY_WORKING));
    assert!(written(&inbox).is_empty());

    let mut waiting = running;
    waiting.door_mut().unwrap().status.as_mut().unwrap().label = "waiting on `npm test`".into();
    lock(&rail.nodes)[0] = waiting;
    crate::nudge(inner, "m").await;
    assert_eq!(written(&inbox), vec![vec![note.id]]);
}

#[tokio::test]
async fn ts10_a_stalled_receiver_gets_its_message() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox, _) = open(dir.path());
    let inner = &messages.inner;
    let idle = lock(&rail.nodes)[0].clone();
    let mut working = idle;
    let status = working.door_mut().unwrap().status.as_mut().unwrap();
    status.kind = Kind::Working;
    status.label = "working".into();
    lock(&rail.nodes)[0] = working.clone();
    let note = pending(&messages, &Actor::daemon(), "are you there");
    crate::nudge(inner, "m").await;
    let seen = {
        let got = lock(&inner.store).get(note.id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap()
    };
    assert_eq!(seen.waiting.as_deref(), Some(failure::BUSY_WORKING));
    assert!(written(&inbox).is_empty());

    working.door_mut().unwrap().status.as_mut().unwrap().label = agents::STALLED.into();
    lock(&rail.nodes)[0] = working;
    crate::nudge(inner, "m").await;
    assert_eq!(written(&inbox), vec![vec![note.id]]);
}

#[tokio::test]
async fn u6307a_a_busy_receiver_keeps_the_messages_own_reason() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, inbox, _) = open(dir.path());
    let inner = &messages.inner;
    let idle = lock(&rail.nodes)[0].clone();
    let mut busy = idle.clone();
    busy.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Working;
    lock(&rail.nodes)[0] = busy;
    let first = pending(&messages, &Actor::daemon(), "first input");
    let unread = pending(&messages, &Actor::daemon(), "unreadable");
    let plain = pending(&messages, &Actor::daemon(), "no reason");
    failure::hold(inner, &[first.id], Some(failure::AWAITING_INPUT));
    failure::hold(inner, &[unread.id], Some(failure::UNREADABLE));
    crate::nudge(inner, "m").await;
    let reason = |id: u32| {
        let got = lock(&inner.store).get(id).unwrap().unwrap();
        failure::with_waiting(inner, got).unwrap().waiting
    };
    assert_eq!(reason(first.id).as_deref(), Some(failure::AWAITING_INPUT));
    assert_eq!(reason(unread.id).as_deref(), Some(failure::UNREADABLE));
    assert_eq!(reason(plain.id).as_deref(), Some(failure::BUSY_WORKING));
    assert!(written(&inbox).is_empty());
}

fn written_by(inbox: &Gated) -> Vec<Vec<u32>> {
    lock(&inbox.inner.batches)
        .iter()
        .map(|batch| batch.iter().map(|w| w.0).collect())
        .collect()
}
