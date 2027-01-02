use super::*;
use crate::inbox::tests::{live, setup};
use std::sync::atomic::Ordering;

fn entry() -> DigestEntry {
    DigestEntry {
        name: "child".into(),
        kind: contracts::Kind::Working,
        earlier: Vec::new(),
        answered: false,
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

fn answer(last: &str) -> DigestEntry {
    DigestEntry {
        last: last.into(),
        answered: true,
        ..entry()
    }
}

#[tokio::test(start_paused = true)]
async fn dtc2a_waiting_quiet_notes_keep_every_answer_oldest_first() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, _) = setup(dir.path());
    let told_again = DigestEntry {
        answered: false,
        ..answer("Half of it is ready.")
    };
    for entry in [
        answer("The outer part is ready."),
        entry(),
        answer("Half of it is ready."),
        told_again,
        answer("Done."),
    ] {
        push(&messages.inner, "stopped", "child-id", &entry, false).await;
    }
    let ledger = messages.inner.pushes.lock().await;
    let (body, _, full) = rollup_body(&ledger.metas["stopped"].waiting);
    assert_eq!(
        body,
        "[digest] [5 updates kept back]\nchild is working\n  answer: The outer part is ready.\n  \
         answer: Half of it is ready.\n  last: Done.\n  open todos: 2"
    );
    assert_eq!(full, None);
}

fn stored(id: u32, entry: &DigestEntry) -> (Message, Payload) {
    let message = Message {
        id,
        from: Actor::daemon(),
        to: "m".into(),
        kind: MessageKind::Note,
        body: push_body(entry),
        reply_to: None,
        status: MessageStatus::Pending,
        reason: None,
        waiting: None,
        resent: false,
        at: 0,
    };
    let payload = Payload::Digest {
        entries: vec![entry.clone()],
        stands_for: 1,
        as_of: Vec::new(),
    };
    (message, payload)
}

#[test]
fn dtc2a_no_fold_of_stored_notes_loses_an_answer() {
    let older = stored(1, &answer("The outer part is ready."));
    let newer = stored(2, &answer("Done."));
    let lines = "\n  answer: The outer part is ready.\n  last: Done.\n";

    let (body, payload) = folded(&answer("Done."), 2, std::slice::from_ref(&older));
    assert!(body.contains(lines), "{body}");
    assert!(payload.is_plain_push(&body));
    let (body, _) = merged((&older.0, &older.1), (&newer.0, &newer.1));
    assert!(body.contains(lines), "{body}");

    let payloads = Payloads(HashMap::from([(1, older.1), (2, newer.1)]));
    assert_eq!(
        bodies_of(&[older.0, newer.0.clone()], &payloads),
        [
            "[digest] child\n  answer: The outer part is ready.".to_owned(),
            newer.0.body
        ]
    );
}

#[test]
fn dtc2a_a_long_plain_push_names_the_notes_it_was_cut_from() {
    let mut long = answer("Done.");
    long.earlier = (0..60)
        .map(|n| format!("{n:03} {}", "x".repeat(100)))
        .collect();
    let (body, payload) = folded(&answer("New."), 61, &[stored(7, &long)]);
    assert!(body.len() <= ROLLUP_BYTES, "{}", body.len());
    assert!(body.starts_with("[digest] [61 earlier updates: #7]\nchild is working\n  answer: 0"));
    assert!(body.contains("\n  answer: Done.\n  last: New.\n"), "{body}");
    assert_eq!(payload.weight(), 61);
}

#[tokio::test(start_paused = true)]
async fn dtc2a_what_a_rollup_cuts_can_be_read_in_full() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, rail, _) = setup(dir.path());
    lock(&rail.nodes).extend([live("door"), live("child-id")]);
    for n in 0..60 {
        let entry = answer(&format!("{n:03} {}", "x".repeat(100)));
        push(&messages.inner, "door", "child-id", &entry, false).await;
    }
    push(&messages.inner, "door", "child-id", &answer("Done."), true).await;
    let store = lock(&messages.inner.store);
    let all = store.list().unwrap();
    let [full, sent] = all.as_slice() else {
        panic!("{all:?}");
    };
    assert!(sent.body.len() <= ROLLUP_BYTES, "{}", sent.body.len());
    assert!(!sent.body.contains("answer: 000 "));
    assert!(sent.body.contains("\n  last: Done.\n"));
    assert!(
        sent.body
            .ends_with(&format!("\n[in full: message_get #{}]", full.id))
    );
    assert!(full.body.contains("\n  answer: 000 "));
    assert_eq!((full.status, &full.to), (MessageStatus::Dropped, &sent.to));
}
