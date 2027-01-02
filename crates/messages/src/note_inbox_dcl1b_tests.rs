use super::ay19_tests::{idle_agy, note};
use super::*;
use contracts::agent::{Channel, NodeId};
use contracts::message::Reason;

async fn unconfirmed() -> (Messages, Arc<super::ay19_tests::Typist>, Ctx, u32) {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let sent = messages.send(&ctx, note("hello")).await.unwrap();
    {
        let store = lock(&messages.inner.store);
        store.record_flight(sent.id, sent.id).unwrap();
        assert!(store.resend(sent.id).unwrap());
        store.record_flight(sent.id, sent.id).unwrap();
    }
    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    super::tg10_tests::no_word_comes(&messages, &typist).await;
    (messages, typist, ctx, sent.id)
}

#[tokio::test(start_paused = true)]
async fn dcl1b_a_note_typed_once_and_never_confirmed_names_its_cause_and_is_never_typed_again() {
    let (messages, typist, _ctx, id) = unconfirmed().await;
    assert!(lock(&typist.typed).is_empty());
    assert_eq!(
        messages.delivery_failure("agy-1"),
        Some(failure::UNCONFIRMED)
    );
    let got = lock(&messages.inner.store).get(id).unwrap().unwrap();
    let shown = failure::with_waiting(&messages.inner, got).unwrap();
    assert_eq!(shown.status, MessageStatus::Pending);
    assert_eq!(shown.waiting.as_deref(), Some(failure::UNCONFIRMED));

    messages.retry_delivery("agy-1").await;
    assert!(lock(&typist.typed).is_empty());
}

#[tokio::test(start_paused = true)]
async fn dcl1b_mark_done_by_an_agent_drops_the_unsent_notes_and_clears_the_failure() {
    let (messages, typist, ctx, id) = unconfirmed().await;
    let agent = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "door-1".into(),
            parent: None,
        },
        ..ctx
    };
    let dropped = messages
        .drop_unsent(&agent, NodeId { id: "agy-1".into() })
        .await
        .unwrap();
    assert_eq!(dropped.iter().map(|m| m.id).collect::<Vec<_>>(), [id]);
    assert_eq!(dropped[0].status, MessageStatus::Dropped);
    assert_eq!(dropped[0].reason, Some(Reason::Removed));
    assert_eq!(messages.delivery_failure("agy-1"), None);

    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());
}

async fn typed_and_waiting() -> (Messages, Arc<super::ay19_tests::Typist>, Ctx, u32, u32) {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Up).await;
    typist.late.store(true, std::sync::atomic::Ordering::SeqCst);
    let typed = messages.send(&ctx, note("first")).await.unwrap();
    lock(&rail.nodes)[0]
        .door_mut()
        .unwrap()
        .status
        .as_mut()
        .unwrap()
        .kind = Kind::Working;
    let waiting = messages.send(&ctx, note("second")).await.unwrap();
    assert_eq!(lock(&typist.typed).len(), 1);
    (messages, typist, ctx, typed.id, waiting.id)
}

#[tokio::test(start_paused = true)]
async fn dcl1g_discard_keeps_a_message_already_on_its_way() {
    let (messages, _typist, ctx, typed, waiting) = typed_and_waiting().await;

    let dropped = messages
        .drop_unsent(&ctx, NodeId { id: "agy-1".into() })
        .await
        .unwrap();

    assert_eq!(dropped.iter().map(|m| m.id).collect::<Vec<_>>(), [waiting]);
    crate::delivery::on_status(&messages.inner, "agy-1", "1", "2", Kind::Working).await;
    let got = lock(&messages.inner.store).get(typed).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn rd11831e_a_withdrawn_order_is_not_given_again() {
    for link in ["message", "stored"] {
        let (messages, typist, ctx, typed, waiting) = typed_and_waiting().await;

        lock(&messages.inner.store)
            .db
            .execute_batch(&format!(
            "INSERT INTO instruction_revisions(revision, agent, work) VALUES (70, 'agy-1', '{{}}');
             INSERT INTO instruction_deliveries(revision, attempt, text, state, first, {link})
             VALUES (70, '1', 'first', 'prepared', 1, {typed});"
        ))
            .unwrap();
        messages.withdraw_first_order(&ctx, "agy-1").await.unwrap();

        crate::delivery::on_status(&messages.inner, "agy-1", "1", "2", Kind::Idle).await;
        let got = |id| lock(&messages.inner.store).get(id).unwrap().unwrap();
        assert_eq!(got(typed).status, MessageStatus::Dropped);
        assert_eq!(got(typed).reason, Some(Reason::Replaced));
        assert_ne!(got(waiting).status, MessageStatus::Dropped);
        assert_eq!(
            lock(&typist.typed)
                .iter()
                .filter(|text| text.contains("first"))
                .count(),
            1
        );
    }
}

#[tokio::test(start_paused = true)]
async fn r8883i_a_first_order_read_in_a_later_attempt_is_submitted() {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Up).await;
    lock(&messages.inner.store)
        .db
        .execute_batch(
            "INSERT INTO instruction_revisions(revision, agent, work) VALUES (70, 'agy-1', '{}');
             INSERT INTO instruction_deliveries(revision, attempt, text, state, first)
             VALUES (70, '1', 'first', 'prepared', 1);",
        )
        .unwrap();
    typist.late.store(true, std::sync::atomic::Ordering::SeqCst);
    let order = messages.send(&ctx, note("first")).await.unwrap();

    lock(&rail.nodes)[0].door_mut().unwrap().attempt = contracts::agent::Ordinal::first().next();
    typist
        .late
        .store(false, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::on_status(&messages.inner, "agy-1", "2", "1", Kind::Idle).await;
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;

    let store = lock(&messages.inner.store);
    let got = store.get(order.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);
    let row = store.db.query_row(
        "SELECT state, message FROM instruction_deliveries",
        [],
        |row| Ok((row.get::<_, String>(0)?, row.get::<_, u32>(1)?)),
    );
    assert_eq!(row.unwrap(), ("submitted".to_owned(), order.id));
}

#[tokio::test(start_paused = true)]
async fn ax11208f_a_hook_leaves_an_urgent_message_already_on_its_way() {
    let (messages, _typist, ctx, typed, waiting) = typed_and_waiting().await;
    lock(&messages.inner.urgent).extend([typed, waiting]);
    let agent = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "agy-1".into(),
            parent: None,
        },
        ..ctx
    };

    let taken = messages
        .take_urgent(&agent, NodeId { id: "agy-1".into() })
        .await
        .unwrap();

    assert!(taken.text.contains("second") && !taken.text.contains("first"));
}
