use super::ay19_tests::{idle_agy, note};
use super::*;
use contracts::agent::Channel;

pub(super) async fn no_word_comes(messages: &Messages, typist: &super::ay19_tests::Typist) {
    typist
        .now
        .fetch_add(failure::TAKEN_UP_MS, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
}

async fn left_in_flight(
    body: &str,
) -> (
    Messages,
    Arc<super::ay19_tests::Typist>,
    contracts::message::Message,
) {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let sent = messages.send(&ctx, note(body)).await.unwrap();
    lock(&messages.inner.store)
        .record_flight(sent.id, sent.id)
        .unwrap();
    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    (messages, typist, sent)
}

#[tokio::test(start_paused = true)]
async fn tg17_a_typing_cut_off_is_submitted_and_never_typed_over() {
    let long = "word ".repeat(400);
    for (body, submitted) in [
        ("hello\nthere", "[from you]\nhello\nthere".to_owned()),
        (&long, format!("[from you]\n{long}")[..1024].to_owned()),
    ] {
        let (messages, typist, sent) = left_in_flight(body).await;
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
        assert_eq!(typist.enters.load(std::sync::atomic::Ordering::SeqCst), 1);

        let shown = |id| lock(&messages.inner.store).get(id).unwrap().unwrap().status;
        messages
            .confirm_submitted("agy-1", "[from you]\nsomething else")
            .await;
        assert_eq!(shown(sent.id), MessageStatus::Pending);
        messages.confirm_submitted("agy-1", &submitted).await;
        assert_eq!(shown(sent.id), MessageStatus::Delivered);
        assert!(lock(&typist.typed).is_empty());
    }
}

#[tokio::test(start_paused = true)]
async fn tg17_a_typing_left_is_submitted_at_the_first_look_and_before_a_prompt() {
    let entered = |typist: &super::ay19_tests::Typist| {
        typist.enters.load(std::sync::atomic::Ordering::SeqCst)
    };
    let (messages, typist, _sent) = left_in_flight("hello").await;
    failure::sweep(&messages.inner).await;
    assert_eq!(entered(&typist), 1);

    let (messages, typist, _sent) = left_in_flight("hello").await;
    messages
        .record_typed_prompt(&Actor::user(), "agy-1", "and then?")
        .await
        .unwrap();
    assert_eq!(entered(&typist), 1);
}

#[tokio::test(start_paused = true)]
async fn tg17_no_enter_goes_onto_the_users_draft() {
    let (messages, typist, _sent) = left_in_flight("hello").await;
    *lock(&typist.wait) = Some(agents::Wait::Draft);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    no_word_comes(&messages, &typist).await;
    assert_eq!(typist.enters.load(std::sync::atomic::Ordering::SeqCst), 0);
    assert!(lock(&typist.typed).is_empty());
    assert_eq!(
        messages.delivery_failure("agy-1"),
        Some(failure::DRAFT_OPEN)
    );
}

#[tokio::test(start_paused = true)]
async fn tg17_no_enter_without_a_typing_on_record() {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let sent = messages.send(&ctx, note("hello")).await.unwrap();
    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    let at = lock(&messages.inner.store).bound(sent.id).unwrap();
    let looks = async || {
        crate::submitted::submit_left(&messages.inner, "agy-1", at)
            .await
            .unwrap();
        typist.enters.load(std::sync::atomic::Ordering::SeqCst)
    };
    assert_eq!(looks().await, 0, "nothing was being typed");

    lock(&messages.inner.store)
        .record_flight(sent.id, sent.id)
        .unwrap();
    failure::typed_unreceipted(&messages.inner, "agy-1", at, &[sent.id]);
    assert_eq!(looks().await, 0, "its typing ended with its Enter");

    lock(&messages.inner.failures).typed.clear();
    assert_eq!(looks().await, 1);
    assert_eq!(looks().await, 1, "a second Enter");
}

#[tokio::test(start_paused = true)]
async fn tg10_unacked_requeued_once() {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let sent = messages.send(&ctx, note("hello")).await.unwrap();
    lock(&messages.inner.store)
        .record_flight(sent.id, sent.id)
        .unwrap();
    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    typist.late.store(true, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(lock(&typist.typed).is_empty());
    no_word_comes(&messages, &typist).await;
    assert_eq!(*lock(&typist.typed), ["[from you, resent]\nhello"]);

    lock(&messages.inner.failures).typed.clear();
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert_eq!(lock(&typist.typed).len(), 1);
    assert_eq!(
        messages.delivery_failure("agy-1"),
        Some(failure::UNCONFIRMED)
    );
}
