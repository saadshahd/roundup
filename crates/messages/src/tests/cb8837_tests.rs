use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use super::*;
use crate::inbox::tests::{BatchInbox, BatchRail, live, pending};

struct Fixture {
    messages: Messages,
    rail: Arc<BatchRail>,
    inbox: Arc<BatchInbox>,
    now: Arc<AtomicI64>,
    passes: tokio::sync::broadcast::Receiver<&'static str>,
}

fn open(dir: &std::path::Path, kind: Kind) -> Fixture {
    let rail = Arc::new(BatchRail::default());
    let mut node = live("m");
    node.door_mut().unwrap().status = Some(Status {
        kind,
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
    let inbox = Arc::new(BatchInbox::default());
    let messages = Messages::open_with(dir, Bus::new(), rail.clone(), env).unwrap();
    messages.set_inbox(inbox.clone());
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
    let passes = messages.inner.completed.subscribe();
    Fixture {
        messages,
        rail,
        inbox,
        now,
        passes,
    }
}

impl Fixture {
    async fn advance(&self, seconds: u64) {
        for _ in 0..seconds {
            tokio::time::advance(Duration::from_secs(1)).await;
            self.now.fetch_add(1_000, Ordering::SeqCst);
            tokio::task::yield_now().await;
        }
    }

    fn passes(&mut self) -> usize {
        let mut count = 0;
        while let Ok(name) = self.passes.try_recv() {
            count += usize::from(name == "clock");
        }
        count
    }

    async fn start(&self) {
        crate::start_listener(&self.messages.inner);
        self.advance(1).await;
    }
}

#[tokio::test(start_paused = true)]
async fn cb8837a_a_waiting_message_costs_no_pass_before_it_is_due() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = open(dir.path(), Kind::Working);
    pending(&f.messages, &Actor::daemon(), "first");
    f.start().await;
    f.advance(3).await;
    f.passes();
    f.advance(120).await;
    assert_eq!(f.passes(), 0, "a busy receiver's Message wakes no pass");
    assert!(lock(&f.inbox.batches).is_empty());
}

#[tokio::test(start_paused = true)]
async fn cb8837b_a_never_acknowledged_message_is_swept_no_more_than_its_schedule_allows() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = open(dir.path(), Kind::Idle);
    let note = pending(&f.messages, &Actor::daemon(), "first");
    f.start().await;
    f.advance(600).await;
    assert_eq!(lock(&f.inbox.batches).len(), 1);
    let passes = f.passes();
    let due = 5;
    assert!(passes <= due + 3, "{passes} passes for {due} due times");
    let still = lock(&f.messages.inner.store).list_pending_to("m").unwrap();
    assert_eq!(still.iter().map(|m| m.id).collect::<Vec<_>>(), [note.id]);
}

#[tokio::test(start_paused = true)]
async fn cb8837c_a_sleeping_clock_never_delays_delivery_past_idle() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = open(dir.path(), Kind::Working);
    let note = pending(&f.messages, &Actor::daemon(), "first");
    f.start().await;
    f.advance(30).await;
    f.passes();
    let mut idle = lock(&f.rail.nodes)[0].clone();
    idle.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Idle;
    lock(&f.rail.nodes)[0] = idle;
    let attempt = contracts::agent::Ordinal::parse("1").unwrap();
    let revision = contracts::agent::Ordinal::parse("3").unwrap();
    crate::delivery::on_status_labeled(
        &f.messages.inner,
        "m",
        &attempt,
        &revision,
        Kind::Idle,
        "",
        0,
    )
    .await;
    let written: Vec<Vec<u32>> = lock(&f.inbox.batches)
        .iter()
        .map(|batch| batch.iter().map(|w| w.0).collect())
        .collect();
    assert_eq!(written, vec![vec![note.id]]);
}
