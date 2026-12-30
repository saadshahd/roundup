use super::*;

fn node_pair() -> Vec<RailNode> {
    vec![
        agent_node("a", Kind::Working),
        agent_node("c", Kind::Working),
    ]
}

async fn ask(h: &Harness) -> Value {
    h.call_as(
        agent("c"),
        "message.send",
        json!({"to": "a", "kind": "question", "body": "q"}),
    )
    .await
    .unwrap()
}

#[tokio::test]
async fn b11635_a_reply_without_a_kind_is_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), node_pair());
    let n = ask(&h).await;

    let reply = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "c", "body": "yes", "replyTo": n["id"]}),
        )
        .await
        .unwrap();

    assert_eq!(reply["kind"], "note");
    assert_eq!(reply["replyTo"], n["id"]);
    assert_eq!(reply["from"]["id"], "a");
    assert_eq!(reply["id"].as_u64().unwrap(), n["id"].as_u64().unwrap() + 1);
    let listed = h.call("message.list", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn b11635_a_reply_with_kind_question_stays_a_question() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), node_pair());
    let n = ask(&h).await;

    let reply = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "c", "kind": "question", "body": "why", "replyTo": n["id"]}),
        )
        .await
        .unwrap();
    assert_eq!(reply["kind"], "question");
    assert_eq!(reply["replyTo"], n["id"]);

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "c", "kind": "shout", "body": "x", "replyTo": n["id"]}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    let listed = h.call("message.list", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn mit2_a_refused_message_read_names_both_ends() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), node_pair());
    let n = ask(&h).await;
    let id = n["id"].as_u64().unwrap();

    let err = h
        .call_as(agent("x"), "message.get", json!({"id": id}))
        .await
        .unwrap_err();

    assert_eq!(err.code, code::FORBIDDEN);
    assert_eq!(
        err.message,
        format!("x may not read message {id}; it is between c and a")
    );
}
