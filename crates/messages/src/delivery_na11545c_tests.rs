use super::*;
use crate::inbox::tests::{setup, setup_at};

#[tokio::test(start_paused = true)]
async fn na11545c_a_late_receipt_ends_every_typed_prompt_without_a_second_typing() {
    let dir = tempfile::tempdir().unwrap();
    let (messages, _, inbox) = setup(dir.path());
    let mut typed = Vec::new();
    for text in ["the answer", "another answer"] {
        typed.push(
            messages
                .hold_typed_prompt(&Actor::user(), "m", text)
                .await
                .unwrap(),
        );
    }
    on_idle(&messages.inner, "m", (1, 2), Pick::Next)
        .await
        .unwrap();
    assert!(lock(&inbox.batches).is_empty());

    on_status(&messages.inner, "m", "1", "9", Kind::Working).await;
    messages.retry_delivery("m").await;

    assert!(lock(&inbox.batches).is_empty());
    for id in typed {
        let message = lock(&messages.inner.store).get(id).unwrap().unwrap();
        assert_eq!(message.status, MessageStatus::Delivered, "{id}");
    }
}

#[tokio::test(start_paused = true)]
async fn na11545c_a_typed_prompt_with_no_turn_start_is_unconfirmed_and_never_written() {
    let dir = tempfile::tempdir().unwrap();
    let now = Arc::new(std::sync::atomic::AtomicI64::new(100_000));
    let read = now.clone();
    let clock = Arc::new(move || read.load(std::sync::atomic::Ordering::SeqCst));
    let (messages, _, inbox) = setup_at(dir.path(), clock);
    let typed = messages
        .hold_typed_prompt(&Actor::user(), "m", "the answer")
        .await
        .unwrap();

    now.fetch_add(
        failure::RECEIPT_GRACE_MS,
        std::sync::atomic::Ordering::SeqCst,
    );
    on_idle(&messages.inner, "m", (1, 2), Pick::Next)
        .await
        .unwrap();

    assert!(lock(&inbox.batches).is_empty());
    assert_eq!(
        messages.failure_to_show("m"),
        Some(failure::UNCONFIRMED),
        "{typed}"
    );
}
