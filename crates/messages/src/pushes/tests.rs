use super::*;
use crate::inbox::tests::{live, setup};
use std::sync::atomic::Ordering;

fn entry() -> DigestEntry {
    DigestEntry {
        name: "child".into(),
        kind: contracts::Kind::Working,
        last: "change".into(),
        todos: 2,
        link: None,
        pads: vec![],
    }
}

fn full(now: i64, waiting: bool) -> Slot {
    Slot {
        sent: std::iter::repeat_n(now, PUSHES).collect(),
        waiting: if waiting {
            vec![("child-id".into(), entry(), 7)]
        } else {
            vec![]
        },
        all_quiet: false,
    }
}

#[tokio::test(start_paused = true)]
async fn b5640d_flush_reads_once_for_waiting_slots_and_never_for_sent_only() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, _) = setup(dir.path());
    let now = (messages.inner.clock)();
    {
        let mut ledger = messages.inner.pushes.lock().await;
        for i in 0..16 {
            ledger.metas.insert(format!("m{i}"), full(now, false));
        }
    }
    flush(&messages.inner).await;
    assert_eq!(rail.reads.load(Ordering::SeqCst), 0);
    {
        let mut ledger = messages.inner.pushes.lock().await;
        assert!(ledger.metas.values().all(|s| s.sent.len() == PUSHES));
        for (id, slot) in &mut ledger.metas {
            slot.waiting.push(("child-id".into(), entry(), 7));
            lock(&rail.nodes).push(live(id));
        }
        lock(&rail.nodes).push(live("child-id"));
    }
    flush(&messages.inner).await;
    assert_eq!(rail.reads.load(Ordering::SeqCst), 1);
    {
        let mut ledger = messages.inner.pushes.lock().await;
        assert!(
            ledger
                .metas
                .values()
                .all(|s| s.sent.len() == PUSHES && s.waiting[0].2 == 7)
        );
        for slot in ledger.metas.values_mut() {
            slot.waiting.clear();
            slot.sent = std::iter::repeat_n(now - WINDOW_MS, PUSHES).collect();
        }
    }
    flush(&messages.inner).await;
    assert_eq!(rail.reads.load(Ordering::SeqCst), 1);
    assert!(messages.inner.pushes.lock().await.metas.is_empty());
}

struct Gate {
    entered: tokio::sync::Notify,
    open: tokio::sync::Notify,
}

#[async_trait::async_trait]
impl crate::NoteInbox for Gate {
    async fn check(&self, _: &str) -> contracts::agent::Inbox {
        self.entered.notify_one();
        self.open.notified().await;
        contracts::agent::Inbox::Ok
    }
    async fn write(
        &self,
        _: &str,
        _: &[agents::claude_code::inbox::Entry],
    ) -> Result<(), contracts::agent::Inbox> {
        Ok(())
    }
}

#[tokio::test(start_paused = true)]
async fn hm8660a_rail_tree_answers_while_a_flush_sends() {
    let dir = tempfile::tempdir().unwrap();
    let rail = Arc::new(crate::inbox::tests::BatchRail::default());
    lock(&rail.nodes).push(live("m"));
    lock(&rail.nodes).push(live("child-id"));
    let env = crate::Env {
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
        clock: Arc::new(|| 100_000),
        fault: Arc::new(|_| Ok(())),
    };
    let messages = Messages::open_with(dir.path(), rpc::Bus::new(), rail.clone(), env).unwrap();
    messages.listen();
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
    let gate = Arc::new(Gate {
        entered: tokio::sync::Notify::new(),
        open: tokio::sync::Notify::new(),
    });
    messages.set_inbox(gate.clone());
    for node in lock(&rail.nodes).iter_mut() {
        if let Some(status) = node.door_mut().and_then(|door| door.status.as_mut()) {
            status.kind = contracts::Kind::Idle;
        }
    }
    messages
        .inner
        .pushes
        .lock()
        .await
        .metas
        .entry("m".into())
        .or_default()
        .waiting
        .push(("child-id".into(), entry(), 1));
    let flushing = tokio::spawn({
        let inner = Arc::clone(&messages.inner);
        async move { flush(&inner).await }
    });
    gate.entered.notified().await;
    let idle = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        messages.waiting_counts(),
    )
    .await
    .expect("waiting_counts waited for the flush")
    .unwrap();
    assert_eq!(idle.get("m").copied().unwrap_or(0), 1);
    let rail_nodes = tokio::time::timeout(
        std::time::Duration::from_millis(100),
        crate::load_rail_nodes(&messages.inner),
    )
    .await
    .expect("the Rail read waited for the flush")
    .unwrap();
    assert_eq!(rail_nodes.len(), lock(&rail.nodes).len());
    gate.open.notify_one();
    flushing.await.unwrap();
}

#[tokio::test(start_paused = true)]
async fn dcl8_kept_back_changes_survive_a_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, _) = setup(dir.path());
    let mut stopped = live("stopped");
    if let Some(door) = stopped.door_mut() {
        door.terminal_id = None;
    }
    lock(&rail.nodes).push(stopped);
    lock(&rail.nodes).push(live("child-id"));
    push(&messages.inner, "stopped", "child-id", &entry(), true).await;
    push(&messages.inner, "stopped", "child-id", &entry(), true).await;
    drop(messages);
    let (messages, _, _) = setup(dir.path());
    let ledger = messages.inner.pushes.lock().await;
    assert_eq!(ledger.metas["stopped"].waiting.len(), 1);
    assert_eq!(ledger.metas["stopped"].waiting[0].2, 2);
}

#[tokio::test(start_paused = true)]
async fn b5640d_flush_preserves_lifecycle_and_retries() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, _) = setup(dir.path());
    let now = (messages.inner.clock)();
    let mut stopped = live("stopped");
    if let Some(door) = stopped.door_mut() {
        door.terminal_id = None;
    }
    lock(&rail.nodes).push(stopped);
    lock(&rail.nodes).push(live("child-id"));
    {
        let mut ledger = messages.inner.pushes.lock().await;
        for id in ["m", "stopped", "removed"] {
            ledger.metas.insert(id.into(), full(now, true));
        }
    }
    rail.fail.store(true, Ordering::SeqCst);
    flush(&messages.inner).await;
    {
        let ledger = messages.inner.pushes.lock().await;
        assert!(
            ledger
                .metas
                .values()
                .all(|s| s.waiting[0].2 == 7 && s.sent.len() == PUSHES)
        );
    }
    rail.fail.store(false, Ordering::SeqCst);
    flush(&messages.inner).await;
    {
        let mut ledger = messages.inner.pushes.lock().await;
        assert!(ledger.metas["removed"].waiting.is_empty());
        assert_eq!(ledger.metas["stopped"].waiting[0].2, 7);
        for slot in ledger.metas.values_mut() {
            slot.sent.clear();
        }
    }
    lock(&messages.inner.store)
        .reserve_retirement("m", "retire")
        .unwrap();
    flush(&messages.inner).await;
    {
        let ledger = messages.inner.pushes.lock().await;
        assert_eq!(ledger.metas["m"].waiting[0].2, 7);
        assert!(ledger.metas["m"].sent.is_empty());
        assert_eq!(ledger.metas["stopped"].waiting[0].2, 7);
    }
    lock(&messages.inner.store)
        .db
        .execute("DELETE FROM message_retirements WHERE agent='m'", [])
        .unwrap();
    flush(&messages.inner).await;
    let ledger = messages.inner.pushes.lock().await;
    assert!(ledger.metas["m"].waiting.is_empty());
    assert_eq!(ledger.metas["m"].sent.len(), 1);
    assert_eq!(ledger.metas["stopped"].waiting[0].2, 7);
    let delivered = lock(&messages.inner.store).list().unwrap();
    assert_eq!(delivered.len(), 1);
    assert_eq!(
        lock(&messages.inner.store)
            .payload(delivered[0].id)
            .unwrap()
            .weight(),
        7
    );
}

#[tokio::test(start_paused = true)]
async fn dtc2a_a_quiet_note_keeps_what_the_child_said_in_the_ones_it_replaces() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, _) = setup(dir.path());
    for last in [
        "The outer part is ready.",
        "working",
        "Done.",
        "ended with no finding",
    ] {
        let entry = DigestEntry {
            last: last.into(),
            ..entry()
        };
        push(&messages.inner, "stopped", "child-id", &entry, false).await;
    }
    let ledger = messages.inner.pushes.lock().await;
    let (body, _) = rollup_body(&ledger.metas["stopped"].waiting);
    assert!(
        body.contains(
            "last: ended with no finding | before: Done. | before: The outer part is ready."
        ),
        "{body}"
    );
}
