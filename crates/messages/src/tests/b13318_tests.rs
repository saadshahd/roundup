use super::*;

#[tokio::test]
async fn b13318_a_send_with_message_and_recipient_says_to_pass_body_and_to() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![
            agent_node("a", Kind::Working),
            agent_node("c", Kind::Working),
        ],
    );

    let err = h
        .call_as(
            agent("a"),
            "message.send",
            json!({"Message": "hi", "Recipient": "c"}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    for needle in [
        "missing field `body`",
        "words go in `body`",
        "id in `to`",
        "`Message`",
        "`Recipient`",
    ] {
        assert!(err.message.contains(needle), "{needle}: {}", err.message);
    }
    let listed = h.call("message.list", json!({})).await.unwrap();
    assert!(listed.as_array().unwrap().is_empty());

    let sent = h
        .call_as(agent("a"), "message.send", json!({"to": "c", "body": "hi"}))
        .await
        .unwrap();
    assert_eq!(sent["body"], "hi");
    assert_eq!(sent["id"], 1);
}
