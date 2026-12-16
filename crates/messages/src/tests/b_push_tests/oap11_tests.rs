use super::*;

#[tokio::test]
async fn oap11_the_roll_up_merges_no_message_and_moves_no_holder() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    let mut asks = Vec::new();
    for (from, body) in [("d", "Which branch?"), ("mid", "Which database?")] {
        let sent = h
            .call_as(
                agent(from),
                "message.send",
                json!({"to": "top", "kind": "question", "body": body}),
            )
            .await
            .unwrap();
        asks.push((from, body, serde_json::from_value::<Message>(sent).unwrap()));
    }
    h.at(60_000).await;
    h.push(&entry("e0", 0)).await;
    let all = h.all().await;
    for (from, body, ask) in &asks {
        let own = all.iter().find(|m| m.id == ask.id).unwrap();
        assert_eq!(own.from, agent(from));
        assert_eq!(own.status, MessageStatus::Pending);
        assert_eq!(own.body, *body);
    }
    for digest in h.standing().await {
        for (_, _, ask) in &asks {
            assert!(
                !digest.body.contains(&format!("#{}", ask.id)),
                "{}",
                digest.body
            );
        }
    }
}
