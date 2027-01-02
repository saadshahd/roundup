use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};

use agents::claude_code::inbox::Entry;
use contracts::agent::Inbox;

use super::*;
use crate::failure;
use crate::inbox::tests::{BatchInbox, BatchRail, live, pending};

#[derive(Default)]
struct Gated {
    inner: BatchInbox,
    input_started: AtomicBool,
    enters: std::sync::atomic::AtomicUsize,
}

#[async_trait::async_trait]
impl crate::NoteInbox for Gated {
    async fn check(&self, _: &str) -> Inbox {
        Inbox::Ok
    }
    async fn admits(&self, _: &str, from: &Actor) -> bool {
        from.kind == ActorKind::User || self.input_started.load(Ordering::SeqCst)
    }
    async fn write(&self, agent: &str, notes: &[Entry]) -> Result<(), Inbox> {
        self.inner.write(agent, notes).await
    }
    async fn enter(&self, _: &str) -> Result<(), agents::PromptError> {
        self.enters.fetch_add(1, Ordering::SeqCst);
        Ok(())
    }
}

fn open(dir: &std::path::Path) -> (Messages, Arc<Gated>, Arc<AtomicI64>) {
    open_on(dir, Bus::new())
}

fn open_on(dir: &std::path::Path, bus: Bus) -> (Messages, Arc<Gated>, Arc<AtomicI64>) {
    open_attempt(dir, bus, (1, 2))
}

fn open_attempt(
    dir: &std::path::Path,
    bus: Bus,
    (attempt, revision): (i64, i64),
) -> (Messages, Arc<Gated>, Arc<AtomicI64>) {
    let rail = Arc::new(BatchRail::default());
    let mut node = live("m");
    node.door_mut().unwrap().status = Some(Status {
        kind: Kind::Idle,
        ..node.status().cloned().expect("live node has a Status")
    });
    let node = crate::tests::node::at(node, &attempt.to_string(), &revision.to_string());
    lock(&rail.nodes).push(node.clone());
    let now = Arc::new(AtomicI64::new(100_000));
    let clock = now.clone();
    let env = Env {
        touches: Arc::new(Touches::in_memory().unwrap()),
        clock: Arc::new(move || clock.load(Ordering::SeqCst)),
        fault: Arc::new(|_| Ok(())),
    };
    let messages = Messages::open_with(dir, bus, rail, env).unwrap();
    let inbox = Arc::new(Gated::default());
    messages.set_inbox(inbox.clone());
    {
        let mut store = lock(&messages.inner.store);
        let ended = store
            .generation("m")
            .unwrap()
            .is_some_and(|state| state.attempt < attempt);
        if !ended {
            store
                .set_generation(
                    "m",
                    crate::store::ReceiverState {
                        attempt,
                        revision,
                        closed_revision: -1,
                        closed: false,
                    },
                )
                .unwrap();
        } else {
            crate::delivery::reconcile_node_into(&mut store, &node, false, &mut Vec::new())
                .unwrap();
        }
    }
    (messages, inbox, now)
}

fn writes(inbox: &Gated) -> Vec<Vec<u32>> {
    lock(&inbox.inner.batches)
        .iter()
        .map(|batch| batch.iter().map(|w| w.0).collect())
        .collect()
}

#[tokio::test]
async fn u6248a_waiting_messages_are_not_delivery_failures() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, inbox, now) = open(dir.path());
    let note = pending(&messages, &Actor::daemon(), "from daemon");
    let inner = &messages.inner;
    for _ in 0..20 {
        failure::sweep(inner).await;
        crate::delivery::deliver_pending(inner, "m").await;
        now.fetch_add(30_000, Ordering::SeqCst);
        assert_eq!(messages.delivery_failure("m"), None);
    }
    assert!(writes(&inbox).is_empty());
    inbox.input_started.store(true, Ordering::SeqCst);
    crate::delivery::deliver_pending(inner, "m").await;
    assert_eq!(writes(&inbox), vec![vec![note.id]]);
}

#[tokio::test]
async fn eo1a_a_note_is_written_once_in_an_attempt_and_shows_after_four_waits() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, inbox, now) = open(dir.path());
    inbox.input_started.store(true, Ordering::SeqCst);
    lock(&messages.inner.failures).jitter = Some(7);
    let note = pending(&messages, &Actor::daemon(), "from daemon");
    let inner = &messages.inner;
    crate::delivery::deliver_pending(inner, "m").await;
    let start = now.load(Ordering::SeqCst);
    let mut shown = None;
    while now.load(Ordering::SeqCst) - start < 40 * 60_000 {
        now.fetch_add(1_000, Ordering::SeqCst);
        failure::sweep(inner).await;
        if shown.is_none() && messages.delivery_failure("m").is_some() {
            shown = Some(now.load(Ordering::SeqCst) - start);
        }
    }
    let shown = shown.expect("a note with no receipt shows");
    let waits = 30_000 + 60_000 + 120_000 + 240_000;
    assert!(
        (waits..=2 * waits + 4_000).contains(&shown),
        "shown after {shown} ms"
    );
    messages.retry_delivery("m").await;
    assert_eq!(writes(&inbox), vec![vec![note.id]]);
    messages.confirm_inbox("m", &[note.id]);
    assert_eq!(messages.delivery_failure("m"), None);
}

#[tokio::test]
async fn eo1a_a_note_the_ended_attempt_never_took_is_written_to_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, inbox, _) = open(dir.path());
    inbox.input_started.store(true, Ordering::SeqCst);
    let note = pending(&messages, &Actor::daemon(), "from daemon");
    let inner = &messages.inner;
    crate::delivery::deliver_pending(inner, "m").await;
    lock(&inner.inbox_written).insert(note.id, 0);
    for _ in 0..2 {
        crate::delivery::deliver_pending(inner, "m").await;
    }
    assert_eq!(writes(&inbox), vec![vec![note.id], vec![note.id]]);
}

#[tokio::test]
async fn eo1c_a_note_in_flight_at_a_restart_is_delivered_by_its_receipt_alone() {
    let dir = tempfile::tempdir().unwrap();
    let note = {
        let (messages, ..) = open(dir.path());
        let note = pending(&messages, &Actor::daemon(), "from daemon");
        lock(&messages.inner.store)
            .record_flight(note.id, note.id)
            .unwrap();
        note
    };
    let (messages, inbox, _) = open(dir.path());
    inbox.input_started.store(true, Ordering::SeqCst);
    let inner = &messages.inner;
    let status = || lock(&inner.store).get(note.id).unwrap().unwrap().status;

    crate::delivery::deliver_pending(inner, "m").await;
    crate::delivery::on_status(inner, "m", "1", "3", Kind::Working).await;
    crate::delivery::deliver_pending(inner, "m").await;
    assert_eq!(status(), MessageStatus::Pending);
    assert!(writes(&inbox).is_empty());

    messages.confirm_inbox("m", &[note.id]);
    assert_eq!(status(), MessageStatus::Delivered);
}

#[tokio::test]
async fn eo1c_a_prompt_typed_by_hand_is_not_written_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    {
        let (messages, ..) = open(dir.path());
        messages
            .hold_typed_prompt(&Actor::user(), "m", "the answer")
            .await
            .unwrap();
    }
    let (messages, inbox, now) = open(dir.path());
    for _ in 0..3 {
        crate::delivery::deliver_pending(&messages.inner, "m").await;
        now.fetch_add(failure::RECEIPT_GRACE_MS, Ordering::SeqCst);
    }
    assert!(writes(&inbox).is_empty());
    assert_eq!(messages.failure_to_show("m"), Some(failure::UNCONFIRMED));
}

#[tokio::test]
async fn tg18_a_prompt_cut_off_mid_typing_is_submitted_and_its_retry_types_nothing() {
    for taken in [false, true] {
        let dir = tempfile::tempdir().unwrap();
        let user = Actor::user();
        {
            let (messages, ..) = open(dir.path());
            for text in ["the answer", "answered"] {
                messages
                    .record_typed_prompt(&user, "m", text)
                    .await
                    .unwrap();
            }
            messages.forget_typed_prompt(&user, "m", "answered");
            if taken {
                messages
                    .confirm_submitted("m", "Follow this instruction: the answer")
                    .await;
            }
        }
        let (messages, inbox, _) = open(dir.path());
        for _ in 0..2 {
            crate::delivery::deliver_pending(&messages.inner, "m").await;
        }
        assert_eq!(inbox.enters.load(Ordering::SeqCst), usize::from(!taken));
        messages
            .confirm_submitted(
                "m",
                "Follow this instruction: <pasted_content id=\"x\">the answer</pasted_content>",
            )
            .await;
        assert!(writes(&inbox).is_empty());

        let retry = |text| messages.recovered_prompt(&user, "m", text).unwrap();
        assert!(retry("answered").is_none());
        let earlier = retry("the answer").unwrap();
        assert_eq!(earlier.status, MessageStatus::Delivered);
        assert!(retry("the answer").is_none());
    }
}

#[tokio::test(start_paused = true)]
async fn tg18_the_same_words_a_minute_after_the_restart_are_a_new_prompt() {
    let dir = tempfile::tempdir().unwrap();
    let user = Actor::user();
    let (messages, ..) = open(dir.path());
    messages
        .record_typed_prompt(&user, "m", "go on")
        .await
        .unwrap();
    drop(messages);
    let (messages, ..) = open(dir.path());
    tokio::time::advance(crate::submitted::RETRY).await;
    assert!(
        messages
            .recovered_prompt(&user, "m", "go on")
            .unwrap()
            .is_none()
    );
}

#[tokio::test]
async fn tg19_a_sent_message_is_not_refused_when_its_touch_cannot_be_saved() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, ..) = open(dir.path());
    let touches = provenance::Touches::open(dir.path()).unwrap();
    storage::connect(dir.path())
        .unwrap()
        .execute_batch(
            "CREATE TRIGGER full BEFORE INSERT ON touches
             BEGIN SELECT RAISE(FAIL, 'database or disk is full'); END",
        )
        .unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(touches),
    };
    let sent = json!({"to": "m", "kind": "note", "body": "go on"});
    messages.call(&ctx, "message.send", sent).await.unwrap();
    assert_eq!(messages.thread("m").unwrap().len(), 1);
}

#[tokio::test]
async fn eo1d_a_receipt_read_after_the_attempt_ended_stops_the_next_write() {
    let dir = tempfile::tempdir().unwrap();
    let note = {
        let (messages, inbox, _) = open(dir.path());
        inbox.input_started.store(true, Ordering::SeqCst);
        let note = pending(&messages, &Actor::daemon(), "from daemon");
        crate::delivery::deliver_pending(&messages.inner, "m").await;
        assert_eq!(writes(&inbox), vec![vec![note.id]]);
        note
    };
    let (messages, inbox, _) = open_attempt(dir.path(), Bus::new(), (2, 1));
    inbox.input_started.store(true, Ordering::SeqCst);
    messages.confirm_inbox("m", &[note.id]);
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert!(writes(&inbox).is_empty());
    let read = lock(&messages.inner.store).get(note.id).unwrap().unwrap();
    assert_eq!(read.status, MessageStatus::Delivered);
}

#[tokio::test]
async fn u177_a_message_waits_for_the_channel_event_then_is_written() {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let (messages, inbox, _) = open_on(dir.path(), bus.clone());
    let mut completed = messages.inner.completed.subscribe();
    messages.listen();
    while completed.recv().await.unwrap() != "initial" {}
    let note = pending(&messages, &Actor::daemon(), "from daemon");
    for channel in [
        contracts::agent::Channel::Pending,
        contracts::agent::Channel::Up,
    ] {
        if channel == contracts::agent::Channel::Up {
            inbox.input_started.store(true, Ordering::SeqCst);
        }
        bus.emit(
            Actor::daemon(),
            EventData::AgentChannel(contracts::agent::ChannelEvent {
                id: "m".into(),
                channel,
            }),
        );
        while completed.recv().await.unwrap() != "on_channel" {}
        if channel == contracts::agent::Channel::Pending {
            assert!(writes(&inbox).is_empty());
        }
    }
    assert_eq!(writes(&inbox), vec![vec![note.id]]);
}

#[tokio::test]
async fn eo2a_a_note_in_flight_in_a_running_attempt_is_not_written_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, inbox, _) = open(dir.path());
    inbox.input_started.store(true, Ordering::SeqCst);
    let note = pending(&messages, &Actor::daemon(), "from daemon");
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert_eq!(writes(&inbox), vec![vec![note.id]]);
    drop(messages);

    let (messages, inbox, now) = open(dir.path());
    inbox.input_started.store(true, Ordering::SeqCst);
    let inner = &messages.inner;
    let start = now.load(Ordering::SeqCst);
    while now.load(Ordering::SeqCst) - start < 40 * 60_000 {
        now.fetch_add(1_000, Ordering::SeqCst);
        failure::sweep(inner).await;
        crate::delivery::deliver_pending(inner, "m").await;
    }
    messages.retry_delivery("m").await;
    assert!(writes(&inbox).is_empty());
    assert_eq!(messages.delivery_failure("m"), Some(failure::UNCONFIRMED));
    messages.confirm_inbox("m", &[note.id]);
    assert_eq!(messages.delivery_failure("m"), None);
    let delivered = lock(&inner.store).get(note.id).unwrap().unwrap();
    assert_eq!(delivered.status, MessageStatus::Delivered);
}

#[tokio::test]
async fn eo2b_a_note_whose_attempt_ended_is_written_once_to_the_next_after_a_restart() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, inbox, _) = open(dir.path());
    inbox.input_started.store(true, Ordering::SeqCst);
    let note = pending(&messages, &Actor::daemon(), "from daemon");
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert_eq!(writes(&inbox), vec![vec![note.id]]);
    drop(messages);

    let (messages, inbox, _) = open_attempt(dir.path(), Bus::new(), (2, 2));
    inbox.input_started.store(true, Ordering::SeqCst);
    crate::observe_rail_nodes(&messages.inner).await.unwrap();
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert_eq!(writes(&inbox), vec![vec![note.id]]);
    drop(messages);

    let (messages, inbox, _) = open_attempt(dir.path(), Bus::new(), (2, 2));
    inbox.input_started.store(true, Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "m").await;
    assert!(writes(&inbox).is_empty());
    assert!(lock(&messages.inner.store).in_flight(note.id).unwrap());
}
