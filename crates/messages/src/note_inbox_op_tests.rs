use super::ay19_tests::{Typist, idle_agy, note};
use super::*;
use contracts::agent::Channel;

async fn three_queued(script: Vec<Handover>) -> (Messages, Arc<Typist>, Vec<u32>) {
    let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
    let mut ids = Vec::new();
    for body in ["one", "two", "three"] {
        ids.push(messages.send(&ctx, note(body)).await.unwrap().id);
    }
    *lock(&typist.plugin) = script.into();
    lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    (messages, typist, ids)
}

fn status(messages: &Messages, id: u32) -> (MessageStatus, Option<String>) {
    let got = lock(&messages.inner.store).get(id).unwrap().unwrap();
    let shown = failure::with_waiting(&messages.inner, got).unwrap();
    (shown.status, shown.waiting)
}

#[tokio::test(start_paused = true)]
async fn op2_each_message_goes_to_the_plugin_alone_in_queue_order() {
    let (messages, typist, ids) = three_queued(vec![Handover::Delivered; 3]).await;
    let handed = lock(&typist.handed).clone();
    assert_eq!(
        handed,
        [
            (ids[0], "[from you]\none".to_owned()),
            (ids[1], "[from you]\ntwo".to_owned()),
            (ids[2], "[from you]\nthree".to_owned()),
        ]
    );
    assert!(lock(&typist.typed).is_empty());
    for id in ids {
        assert_eq!(status(&messages, id), (MessageStatus::Delivered, None));
    }
}

#[tokio::test(start_paused = true)]
async fn op3_what_the_plugin_does_not_take_is_typed_one_per_idle() {
    let (messages, typist, ids) = three_queued(vec![Handover::Delivered, Handover::Typed]).await;
    assert_eq!(lock(&typist.handed).len(), 1);
    assert_eq!(*lock(&typist.typed), ["[from you]\ntwo"]);
    assert_eq!(status(&messages, ids[0]).0, MessageStatus::Delivered);
    assert_eq!(status(&messages, ids[1]).0, MessageStatus::Delivered);
    assert_eq!(
        status(&messages, ids[2]),
        (
            MessageStatus::Pending,
            Some(failure::RECEIVER_BUSY.to_owned())
        )
    );

    let (messages, typist, ids) = three_queued(Vec::new()).await;
    assert!(lock(&typist.handed).is_empty());
    assert_eq!(*lock(&typist.typed), ["[from you]\none"]);
    assert_eq!(status(&messages, ids[0]).0, MessageStatus::Delivered);
    assert_eq!(status(&messages, ids[1]).0, MessageStatus::Pending);
}

#[tokio::test(start_paused = true)]
async fn op5_an_unacked_handover_awaits_its_receipt_and_types_nothing() {
    let (messages, typist, ids) =
        three_queued(vec![Handover::Unacked("no reply in time".into())]).await;
    assert_eq!(lock(&typist.handed).len(), 1);
    assert!(lock(&typist.typed).is_empty());
    assert_eq!(
        status(&messages, ids[0]),
        (
            MessageStatus::Pending,
            Some(failure::AWAITING_RECEIPT.to_owned())
        )
    );
    for id in &ids[1..] {
        assert_eq!(
            status(&messages, *id),
            (
                MessageStatus::Pending,
                Some(failure::RECEIVER_BUSY.to_owned())
            )
        );
        assert!(!lock(&messages.inner.store).in_flight(*id).unwrap());
    }
    assert!(lock(&messages.inner.store).in_flight(ids[0]).unwrap());
}

#[tokio::test(start_paused = true)]
async fn op7_a_message_opencode_kept_is_not_given_again() {
    for (stored, typed) in [
        (Stored::Read, Vec::new()),
        (Stored::Waiting, vec![submitted::QUEUE_WAITS.to_owned()]),
    ] {
        let (messages, rail, typist, ctx) = idle_agy(Channel::Missing).await;
        let kept = messages.send(&ctx, note("hello")).await.unwrap().id;
        *lock(&typist.stored) = Some(stored);
        lock(&rail.nodes)[0].door_mut().unwrap().channel = Some(Channel::Up);

        crate::delivery::deliver_pending(&messages.inner, "agy-1").await;

        assert_eq!(*lock(&typist.typed), typed, "{stored:?}");
        assert_eq!(status(&messages, kept).0, MessageStatus::Delivered);
    }
}

#[tokio::test(start_paused = true)]
async fn op8_a_queue_that_a_stop_left_waiting_goes_on_at_the_next_rest() {
    let (messages, typist, ids) = three_queued(vec![Handover::Delivered; 3]).await;
    for id in ids {
        assert_eq!(status(&messages, id).0, MessageStatus::Delivered);
    }
    typist
        .queue_waits
        .store(true, std::sync::atomic::Ordering::SeqCst);
    crate::delivery::deliver_pending(&messages.inner, "agy-1").await;
    assert!(
        lock(&typist.typed).is_empty(),
        "its turn has yet to show in its Status"
    );

    for _ in 0..2 {
        crate::delivery::on_status(&messages.inner, "agy-1", "2", "1", Kind::Idle).await;
    }
    assert_eq!(*lock(&typist.typed), [submitted::QUEUE_WAITS]);
}
