use super::ay19_tests::{idle_agy, note};
use super::*;
use contracts::agent::Channel;
use contracts::message::{ListParams, MessageId};
use std::sync::atomic::Ordering;
use std::time::Duration;

#[tokio::test(start_paused = true)]
async fn tg15_send_now_clears_the_draft_and_types_only_a_message_on_the_draft() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    *lock(&typist.wait) = Some(agents::Wait::Quiet(Duration::from_secs(1)));
    let typing = messages.send(&ctx, note("while you type")).await.unwrap();
    assert_eq!(typing.waiting.as_deref(), Some(failure::DRAFT_OPEN));
    assert_eq!(
        messages.failure_to_show("agy-1"),
        None,
        "a quiet wait is no failure"
    );
    assert_eq!(messages.delivery_failure("agy-1"), None);
    let quiet = messages.send_now(&ctx, MessageId { id: typing.id }).await;
    assert_eq!(typist.clears.load(Ordering::SeqCst), 1);
    assert_eq!(quiet.unwrap().waiting.as_deref(), Some(failure::DRAFT_OPEN));

    *lock(&typist.wait) = Some(agents::Wait::Draft);
    let later = messages.send(&ctx, note("after it")).await.unwrap();
    assert_eq!(messages.failure_to_show("agy-1"), Some(failure::DRAFT_OPEN));
    assert!(lock(&typist.typed).is_empty());

    let agent = Ctx {
        actor: Actor {
            kind: ActorKind::Agent,
            id: "agy-2".into(),
            parent: None,
        },
        bus: ctx.bus.clone(),
        touches: Arc::clone(&ctx.touches),
    };
    let refused = messages.send_now(&agent, MessageId { id: typing.id }).await;
    assert!(matches!(refused, Err(Error::Forbidden(_))));
    assert_eq!(typist.clears.load(Ordering::SeqCst), 1);

    let sent = messages
        .send_now(&ctx, MessageId { id: typing.id })
        .await
        .unwrap();
    assert_eq!(sent.status, MessageStatus::Delivered);
    assert_eq!(typist.clears.load(Ordering::SeqCst), 2);
    assert_eq!(lock(&typist.typed).len(), 1);
    let later = messages.get_or_not_found(later.id).unwrap();
    let later = failure::with_waiting(&messages.inner, later).unwrap();
    assert_eq!(later.waiting.as_deref(), Some(failure::RECEIVER_BUSY));
    assert_eq!(messages.delivery_failure("agy-1"), None);

    let again = messages.send_now(&ctx, MessageId { id: typing.id }).await;
    assert!(matches!(again, Err(Error::Conflict(_))));
    assert_eq!(typist.clears.load(Ordering::SeqCst), 2);
}

#[tokio::test(start_paused = true)]
async fn tg16_a_retyped_message_reads_resent() {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let lost = messages.send(&ctx, note("hello")).await.unwrap();
    let fresh = messages.send(&ctx, note("again")).await.unwrap();
    lock(&messages.inner.store)
        .record_flight(lost.id, lost.id)
        .unwrap();
    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    typist.late.store(true, Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    typist.now.fetch_add(failure::TAKEN_UP_MS, Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    let listed = messages
        .list(
            &ctx,
            ListParams {
                to: Some("agy-1".into()),
                id: None,
                status: Some(MessageStatus::Pending),
            },
        )
        .await
        .unwrap();
    let resent = |id: u32| listed.iter().find(|m| m.id == id).map(|m| m.resent);
    assert_eq!(resent(lost.id), Some(true));
    assert_eq!(resent(fresh.id), Some(false));
}
