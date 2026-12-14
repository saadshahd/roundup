use super::*;

async fn send(h: &Harness, from: &str, kind: &str, body: &str) -> Result<Value, rpc::RpcError> {
    h.call_as(
        agent(from),
        "message.send",
        json!({"to": "d", "kind": kind, "body": body}),
    )
    .await
}

async fn fill(h: &Harness, senders: &[(&str, &str)]) {
    for (n, (from, kind)) in senders.iter().enumerate() {
        send(h, from, kind, &format!("m{n}")).await.unwrap();
    }
}

#[tokio::test]
async fn b9999_a_sender_at_the_bound_replaces_its_oldest_pending_message() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path(), vec![agent_node("d", Kind::Working)]);
    let mut senders = vec![("s", "question"), ("s", "note"), ("s", "note")];
    senders.extend((0..29).map(|_| ("o", "note")));
    fill(&h, &senders).await;
    h.events();

    let sent = send(&h, "s", "note", "new").await.unwrap();

    assert_eq!(sent["id"], 33);
    assert_eq!(sent["status"], "pending");
    let replaced = h
        .call_as(agent("s"), "message.get", json!({"id": 2}))
        .await
        .unwrap();
    assert_eq!(replaced["status"], "dropped");
    assert_eq!(replaced["reason"], "replaced");
    let question = h
        .call_as(agent("s"), "message.get", json!({"id": 1}))
        .await
        .unwrap();
    assert_eq!(question["status"], "pending");
    let pending = h
        .call("message.list", json!({"to": "d", "status": "pending"}))
        .await
        .unwrap();
    assert_eq!(pending.as_array().unwrap().len(), 32);
    assert_eq!(h.events(), ["message.sent", "message.dropped"]);

    let other = tempfile::tempdir().unwrap();
    let only_questions = Harness::new(other.path(), vec![agent_node("d", Kind::Working)]);
    let mut all = vec![("s", "question"), ("s", "question")];
    all.extend((0..30).map(|_| ("o", "note")));
    fill(&only_questions, &all).await;
    send(&only_questions, "s", "question", "new").await.unwrap();
    let gone = only_questions
        .call_as(agent("s"), "message.get", json!({"id": 1}))
        .await
        .unwrap();
    assert_eq!(gone["reason"], "replaced");
}

#[tokio::test]
async fn b9999_a_sender_with_no_pending_message_gets_the_inbox_full_error() {
    let dir = tempfile::tempdir().unwrap();
    let mut h = Harness::new(dir.path(), vec![agent_node("d", Kind::Working)]);
    let senders: Vec<_> = (0..32).map(|_| ("o", "note")).collect();
    fill(&h, &senders).await;
    h.events();

    let err = send(&h, "t", "question", "hi").await.unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
    assert_eq!(
        err.message,
        "d already has 32 pending Messages and is not reading them (Status: status)"
    );
    assert_eq!(h.events(), Vec::<String>::new());
    let own = send(&h, "o", "note", "again").await.unwrap();
    assert_eq!(own["id"], 33);
}
