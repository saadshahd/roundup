use super::ay19_tests::{Typist, idle_agy, note};
use super::*;
use contracts::agent::Channel;
use contracts::message::StopHandoverParams;
use serde_json::json;

async fn mid_turn() -> (
    Messages,
    Arc<crate::inbox::tests::BatchRail>,
    Arc<Typist>,
    Ctx,
) {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Up).await;
    set_kind(&rail, Kind::Working);
    (messages, rail, typist, ctx)
}

fn set_kind(rail: &crate::inbox::tests::BatchRail, kind: Kind) {
    let mut nodes = lock(&rail.nodes);
    let door = nodes[0].door_mut().unwrap();
    let status = door.status.as_mut().unwrap();
    status.kind = kind;
    door.status_revision = door.status_revision.as_ref().and_then(|at| at.next());
}

async fn stop(messages: &Messages, turn: &str, continued: bool) -> Value {
    let ctx = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "agy-1".into(),
            parent: None,
        },
        bus: Bus::new(),
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
    };
    let params = StopHandoverParams {
        id: "agy-1".into(),
        attempt: contracts::agent::Ordinal::first(),
        payload: json!({"turn_id": turn, "stop_hook_active": continued}),
    };
    messages.stop_handover(&ctx, params).await.unwrap().answer
}

fn status(messages: &Messages, id: u32) -> (MessageStatus, Option<String>) {
    let got = lock(&messages.inner.store).get(id).unwrap().unwrap();
    let shown = failure::with_waiting(&messages.inner, got).unwrap();
    (shown.status, shown.waiting)
}

fn block(reason: &str) -> Value {
    json!({"decision": "block", "reason": reason})
}

#[tokio::test(start_paused = true)]
async fn ch2_a_stop_hands_every_queued_message_in_one_reason_or_lets_it_stop() {
    let (messages, _rail, typist, ctx) = mid_turn().await;
    assert_eq!(stop(&messages, "t1", false).await, json!({}));
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    let two = messages.send(&ctx, note("two")).await.unwrap().id;
    assert_eq!(
        stop(&messages, "t1", false).await,
        block("[from you]\none\n\n[from you]\ntwo")
    );
    assert!(lock(&typist.typed).is_empty());
    for id in [one, two] {
        assert_eq!(
            status(&messages, id),
            (MessageStatus::Pending, Some(handover::HANDED.to_owned()))
        );
    }
}

#[tokio::test(start_paused = true)]
async fn ch3_only_the_same_turn_continued_acknowledges_a_handover() {
    let (messages, _rail, _typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    assert_eq!(stop(&messages, "t1", true).await, json!({}));
    assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));

    let (messages, _rail, _typist, ctx) = mid_turn().await;
    messages.send(&ctx, note("one")).await.unwrap();
    stop(&messages, "t1", false).await;
    assert_eq!(
        stop(&messages, "t1", false).await,
        block("[from you, resent]\none")
    );

    let (messages, _rail, _typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    assert_eq!(
        stop(&messages, "t2", false).await,
        block("[from you, resent]\none")
    );
    assert_eq!(stop(&messages, "t3", true).await, json!({}));
    assert_eq!(
        status(&messages, one),
        (
            MessageStatus::Pending,
            Some(failure::UNCONFIRMED.to_owned())
        )
    );
}

#[tokio::test(start_paused = true)]
async fn ch4_typing_skips_a_handed_message_until_the_grace_ends() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    set_kind(&rail, Kind::Idle);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());

    typist.now.fetch_add(
        failure::RECEIPT_GRACE_MS,
        std::sync::atomic::Ordering::SeqCst,
    );
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert_eq!(*lock(&typist.typed), ["[from you, resent]\none"]);
    assert_eq!(status(&messages, one).0, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn ch3_the_engines_word_delivers_even_after_a_failed_retyping() {
    let (messages, rail, typist, ctx) = mid_turn().await;
    let one = messages.send(&ctx, note("one")).await.unwrap().id;
    stop(&messages, "t1", false).await;
    set_kind(&rail, Kind::Idle);
    typist.now.fetch_add(
        failure::RECEIPT_GRACE_MS,
        std::sync::atomic::Ordering::SeqCst,
    );
    typist.fail.store(true, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(!lock(&messages.inner.store).in_flight(one).unwrap());

    assert_eq!(stop(&messages, "t1", true).await, json!({}));
    assert_eq!(status(&messages, one), (MessageStatus::Delivered, None));
}
