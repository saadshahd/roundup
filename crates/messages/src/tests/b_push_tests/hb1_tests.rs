use super::*;

fn blocked(child: &str) -> DigestEntry {
    DigestEntry {
        name: format!("Fix {child}"),
        kind: Kind::Blocked,
        earlier: Vec::new(),
        answered: false,
        last: "waiting on an answer".into(),
        todos: 1,
        link: Some(format!("roundup://agent/{child}?project=p")),
        pads: vec![],
    }
}

impl Pushes {
    async fn reply(&self, to: &str, reply_to: u32) {
        let sent = self
            .call_as(
                agent("top"),
                "message.send",
                json!({"to": to, "kind": "note", "body": "use main", "replyTo": reply_to}),
            )
            .await
            .unwrap();
        let sent: Message = serde_json::from_value(sent).unwrap();
        lock(&self.messages.inner.store)
            .record_flight(sent.id, 1)
            .unwrap();
        crate::flight::confirm_ids(&self.messages.inner, to, &[sent.id]);
    }

    async fn open_blocked(&self) -> usize {
        self.standing()
            .await
            .iter()
            .filter(|m| m.status == MessageStatus::Pending)
            .count()
    }
}

#[tokio::test]
async fn hb1_a_delivered_reply_drops_the_child_queued_blocked_digest() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    let question = h.ask("d", "question").await;
    h.push(&blocked("d")).await;
    h.push(&blocked("c")).await;
    assert_eq!(h.open_blocked().await, 2);
    h.reply("d", question.id).await;
    let open = h.standing().await;
    let open: Vec<_> = open
        .iter()
        .filter(|m| m.status == MessageStatus::Pending)
        .collect();
    assert_eq!(open.len(), 1);
    assert!(open[0].body.contains("Fix c"), "{}", open[0].body);
}

#[tokio::test]
async fn hb1_a_later_block_is_still_delivered() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    let question = h.ask("d", "question").await;
    h.push(&blocked("d")).await;
    h.reply("d", question.id).await;
    assert_eq!(h.open_blocked().await, 0);
    h.push(&blocked("d")).await;
    assert_eq!(h.open_blocked().await, 1);
}
