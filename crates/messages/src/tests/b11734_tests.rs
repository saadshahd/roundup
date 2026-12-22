use super::*;

#[tokio::test]
async fn b11734_a_send_with_text_and_no_body_says_to_pass_body() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![
            agent_node("a", Kind::Working),
            agent_node("c", Kind::Working),
        ],
    );

    let err = h
        .call_as(agent("a"), "message.send", json!({"to": "c", "text": "hi"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message.contains("missing field `body`"),
        "{}",
        err.message
    );
    assert!(
        err.message.contains("words go in `body`"),
        "{}",
        err.message
    );
    let listed = h.call("message.list", json!({})).await.unwrap();
    assert!(listed.as_array().unwrap().is_empty());

    let sent = h
        .call_as(agent("a"), "message.send", json!({"to": "c", "body": "hi"}))
        .await
        .unwrap();
    assert_eq!(sent["body"], "hi");
    assert_eq!(sent["id"], 1);
}
