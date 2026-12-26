use super::ay19_tests::{idle_agy, note};
use super::*;
use contracts::agent::Channel;
use std::sync::atomic::Ordering;

const MINUTE: i64 = 60_000;

async fn typing() -> (Messages, Arc<super::ay19_tests::Typist>) {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    *lock(&typist.wait) = Some(agents::Wait::Draft);
    *lock(&typist.idle) = Some(1_000);
    messages.send(&ctx, note("while you type")).await.unwrap();
    assert_eq!(
        messages.delivery_failure("agy-1"),
        Some(failure::DRAFT_OPEN)
    );
    (messages, typist)
}

#[tokio::test(start_paused = true)]
async fn dcl1e_the_draft_cause_shows_one_minute_after_the_last_key() {
    let (messages, typist) = typing().await;
    assert_eq!(messages.failure_to_show("agy-1"), None);
    *lock(&typist.idle) = Some(MINUTE - 1);
    assert_eq!(messages.failure_to_show("agy-1"), None);
    *lock(&typist.idle) = Some(MINUTE);
    assert_eq!(messages.failure_to_show("agy-1"), Some(failure::DRAFT_OPEN));
}

#[tokio::test(start_paused = true)]
async fn dcl1e_submitting_or_typing_again_on_the_draft_hides_the_sign() {
    let (messages, typist) = typing().await;
    *lock(&typist.idle) = Some(MINUTE);
    assert!(messages.failure_to_show("agy-1").is_some());
    *lock(&typist.idle) = Some(5_000);
    assert_eq!(messages.failure_to_show("agy-1"), None, "typing again");
    *lock(&typist.idle) = Some(MINUTE);
    assert!(messages.failure_to_show("agy-1").is_some());
    *lock(&typist.idle) = None;
    assert_eq!(messages.failure_to_show("agy-1"), None, "text submitted");
    assert_eq!(
        messages.delivery_failure("agy-1"),
        Some(failure::DRAFT_OPEN)
    );
}

#[tokio::test(start_paused = true)]
async fn dcl1e_a_restart_counts_the_minute_as_passed() {
    let (messages, typist) = typing().await;
    *lock(&typist.idle) = Some(i64::MAX);
    assert_eq!(messages.failure_to_show("agy-1"), Some(failure::DRAFT_OPEN));
}

#[tokio::test(start_paused = true)]
async fn dcl1e_only_a_draft_waiting_agent_holds_one_deadline() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    let mut events = messages.inner.bus.subscribe();
    *lock(&typist.wait) = Some(agents::Wait::Draft);
    *lock(&typist.idle) = Some(10_000);
    messages.send(&ctx, note("while you type")).await.unwrap();
    messages.send(&ctx, note("and more")).await.unwrap();
    let now = typist.now.load(Ordering::SeqCst);

    let due = failure::sign_pass(&messages.inner);
    assert_eq!(due, Some(now + MINUTE - 10_000));
    while events.try_recv().is_ok() {}

    *lock(&typist.idle) = Some(MINUTE);
    failure::sign_pass(&messages.inner);
    let mut told = 0;
    while let Ok(event) = events.try_recv() {
        told += matches!(event.data, contracts::EventData::RailChanged) as usize;
    }
    assert_eq!(told, 1);
}

#[tokio::test(start_paused = true)]
async fn dcl1e_the_write_failure_shows_at_the_fourth_failed_try_and_goes_when_a_write_lands() {
    let (messages, _rail, typist, ctx) = idle_agy(Channel::Up).await;
    typist.fail.store(true, Ordering::SeqCst);
    messages.send(&ctx, note("first")).await.unwrap();
    for tries in 2..=4 {
        assert_eq!(messages.failure_to_show("agy-1"), None, "{tries} tries");
        messages.retry_delivery("agy-1").await;
    }
    assert_eq!(
        messages.failure_to_show("agy-1"),
        Some(failure::WRITE_FAILED)
    );

    typist.fail.store(false, Ordering::SeqCst);
    messages.retry_delivery("agy-1").await;
    assert_eq!(messages.failure_to_show("agy-1"), None);
    assert_eq!(messages.delivery_failure("agy-1"), None);
}

#[tokio::test(start_paused = true)]
async fn dcl1e_never_confirmed_and_unreadable_show_as_before() {
    let (messages, _rail, _typist, ctx) = idle_agy(Channel::Missing).await;
    messages.send(&ctx, note("hello")).await.unwrap();
    for cause in [failure::UNCONFIRMED, failure::UNREADABLE] {
        failure::record(&messages.inner, "agy-1", cause);
        assert_eq!(messages.failure_to_show("agy-1"), Some(cause));
    }
}

#[tokio::test(start_paused = true)]
async fn dcl1e_only_roundup_updates_or_a_busy_agent_never_show() {
    let (messages, _rail, typist, mut ctx) = idle_agy(Channel::Up).await;
    *lock(&typist.wait) = Some(agents::Wait::Draft);
    *lock(&typist.idle) = Some(MINUTE);
    ctx.actor = Actor {
        kind: ActorKind::Ext,
        id: "extension".into(),
        parent: None,
    };
    messages.send(&ctx, note("an update")).await.unwrap();
    assert_eq!(
        messages.delivery_failure("agy-1"),
        Some(failure::DRAFT_OPEN)
    );
    assert_eq!(messages.failure_to_show("agy-1"), None, "only updates wait");

    let (busy, rail, _typist, ctx) = idle_agy(Channel::Up).await;
    lock(&rail.nodes)[0]
        .door_mut()
        .unwrap()
        .status
        .as_mut()
        .unwrap()
        .kind = contracts::Kind::Working;
    let sent = busy.send(&ctx, note("later")).await.unwrap();
    assert_eq!(sent.status, MessageStatus::Pending);
    assert_eq!(busy.failure_to_show("agy-1"), None, "a busy Agent");
}

fn rail_changes(events: &mut rpc::Live) -> usize {
    let mut told = 0;
    while let Ok(event) = events.try_recv() {
        told += matches!(event.data, contracts::EventData::RailChanged) as usize;
    }
    told
}

#[tokio::test(start_paused = true)]
async fn dcl1f_typing_again_on_the_draft_emits_rail_changed_and_hides_the_sign() {
    let (messages, typist) = typing().await;
    let mut events = messages.inner.bus.subscribe();
    *lock(&typist.idle) = Some(MINUTE);
    failure::sign_pass(&messages.inner);
    assert_eq!(rail_changes(&mut events), 1);

    *lock(&typist.idle) = Some(0);
    typist.keys.notify_one();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    assert_eq!(rail_changes(&mut events), 1);
    assert_eq!(messages.failure_to_show("agy-1"), None);

    typist.keys.notify_one();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    assert_eq!(rail_changes(&mut events), 0, "a key while hidden");
}

#[tokio::test(start_paused = true)]
async fn dcl1f_the_sign_returns_one_minute_after_the_new_key() {
    let (messages, typist) = typing().await;
    let mut events = messages.inner.bus.subscribe();
    *lock(&typist.idle) = Some(MINUTE);
    failure::sign_pass(&messages.inner);
    *lock(&typist.idle) = Some(0);
    typist.keys.notify_one();
    tokio::time::sleep(std::time::Duration::from_millis(1)).await;
    while events.try_recv().is_ok() {}

    let now = typist.now.load(Ordering::SeqCst);
    assert_eq!(failure::sign_pass(&messages.inner), Some(now + MINUTE));
    *lock(&typist.idle) = Some(MINUTE);
    failure::sign_pass(&messages.inner);
    assert_eq!(rail_changes(&mut events), 1);
    assert_eq!(messages.failure_to_show("agy-1"), Some(failure::DRAFT_OPEN));
}
