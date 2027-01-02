use contracts::agent::DigestEntry;
use serde_json::json;

use super::b_push_tests::{Pushes, entry};
use super::*;

fn blocked(name: &str) -> DigestEntry {
    DigestEntry {
        kind: Kind::Blocked,
        earlier: Vec::new(),
        answered: false,
        last: "which way?".into(),
        ..entry(name, 0)
    }
}

async fn replied(h: &Pushes) {
    let asked: Message = serde_json::from_value(
        h.call_as(
            agent("d"),
            "message.send",
            json!({"to":"top", "kind":"question", "body":"which way?"}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    let mut reply: Message = serde_json::from_value(
        h.call_as(
            agent("top"),
            "message.send",
            json!({"to":"d", "kind":"note", "body":"left", "replyTo": asked.id}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    reply.status = MessageStatus::Delivered;
    h.bus.emit(
        Actor::daemon(),
        contracts::event::EventData::MessageDelivered(Box::new(reply)),
    );
    tokio::time::sleep(std::time::Duration::from_millis(50)).await;
}

#[tokio::test]
async fn ax11230a_a_delivered_reply_drops_the_queued_blocked_digest() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.messages
        .push_digest("top", "d", &blocked("d"), true)
        .await;
    h.messages
        .push_digest("top", "d", &blocked("d"), false)
        .await;
    assert_eq!(h.standing().await.len(), 1);
    replied(&h).await;
    assert!(h.standing().await.is_empty());
    assert_eq!(h.messages.inner.pushes.lock().await.waiting_count("top"), 0);
    h.at(60_000).await;
    assert!(h.standing().await.is_empty());
}

#[tokio::test]
async fn ax11230a_a_later_block_after_the_reply_is_still_pushed_once() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.messages
        .push_digest("top", "d", &blocked("d"), true)
        .await;
    replied(&h).await;
    h.messages
        .push_digest("top", "d", &blocked("d"), true)
        .await;
    h.at(60_000).await;
    let standing = h.standing().await;
    assert_eq!(standing.len(), 1);
    assert_eq!(h.pl(&standing[0]).entries().len(), 1);
}
