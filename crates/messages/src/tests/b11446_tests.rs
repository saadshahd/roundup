use super::*;

fn node_pair() -> Vec<RailNode> {
    vec![
        agent_node("a", Kind::Working),
        agent_node("c", Kind::Working),
    ]
}

#[tokio::test]
async fn b11446_a_send_without_a_kind_is_a_note() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), node_pair());

    let bare = h
        .call_as(agent("a"), "message.send", json!({"to": "c", "body": "hi"}))
        .await
        .unwrap();
    let named = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"to": "c", "kind": "note", "body": "again"}),
        )
        .await
        .unwrap();

    assert_eq!(bare["kind"], "note");
    assert_eq!(bare["from"]["id"], "a");
    assert_eq!(named["kind"], "note");
    assert_eq!(
        bare["id"].as_u64().unwrap() + 1,
        named["id"].as_u64().unwrap()
    );
    let listed = h.call("message.list", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 2);
}

#[tokio::test]
async fn b11446_a_bad_or_null_kind_is_invalid_params() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(dir.path(), node_pair());
    for params in [
        json!({"to": "c", "kind": "shout", "body": "hi"}),
        json!({"to": "c", "kind": null, "body": "hi"}),
    ] {
        let err = h
            .call_as(agent("a"), "message.send", params.clone())
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS, "{params}");
        assert!(err.message.contains("kind"), "{}", err.message);
        assert!(err.message.contains("note"), "{}", err.message);
        assert!(err.message.contains("question"), "{}", err.message);
    }
    let listed = h.call("message.list", json!({})).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 0);
}
