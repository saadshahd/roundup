use super::*;

#[tokio::test]
async fn cb8787l_a_lagged_answer_rescan_reads_only_the_replies() {
    let dir = tempfile::tempdir().unwrap();
    let h = Harness::new(
        dir.path(),
        vec![
            agent_node("a", Kind::Working),
            agent_node("c", Kind::Working),
        ],
    );
    let mut question = 0;
    for n in 0..30 {
        let sent = h
            .call_as(
                agent("c"),
                "message.send",
                json!({"to": "a", "kind": "question", "body": format!("q{n}")}),
            )
            .await
            .unwrap();
        question = sent["id"].as_u64().unwrap();
    }
    h.call_as(
        agent("a"),
        "message.send",
        json!({"to": "c", "body": "yes", "replyTo": question}),
    )
    .await
    .unwrap();

    let replies = h.messages.replies().unwrap();

    assert_eq!(replies.len(), 1);
    assert_eq!(replies[0].reply_to, Some(question as u32));
    assert_eq!(replies[0].to, "c");
    assert_eq!(h.messages.history().unwrap().len(), 31);
}
