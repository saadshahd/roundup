use super::*;

impl Pushes {
    pub(super) async fn ask(&self, from: &str, kind: &str) -> Message {
        let sent = self
            .call_as(
                agent(from),
                "message.send",
                json!({"to": "top", "kind": kind, "body": "Which branch should I use?"}),
            )
            .await
            .unwrap();
        serde_json::from_value(sent).unwrap()
    }

    fn queue(&self) -> Vec<u32> {
        let (attempt, _) = crate::delivery::binding(
            self.rail
                .0
                .lock()
                .unwrap()
                .iter()
                .find(|n| n.id == "top")
                .unwrap(),
        );
        lock(&self.messages.inner.store)
            .pending_queue("top", (attempt, i64::MAX))
            .unwrap()
            .iter()
            .map(|m| m.id)
            .collect()
    }
}

#[tokio::test]
async fn oap9_a_question_beside_pending_digests_stays_its_own_message() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    for n in 0..3 {
        h.push(&entry(&format!("e{n}"), n)).await;
    }
    let ask = h.ask("d", "question").await;
    for n in 0..40_u32 {
        h.at(i64::from(n / 8) * 60_000).await;
        h.push(&entry(&format!("f{}", n % 2 + 10 * (n / 2)), n))
            .await;
    }
    let all = h.all().await;
    let own = all.iter().find(|m| m.id == ask.id).unwrap();
    assert_eq!(own.status, MessageStatus::Pending);
    assert_eq!(own.from, agent("d"));
    let cited = format!("#{}", ask.id);
    for digest in h.standing().await {
        assert!(
            !digest
                .body
                .split_whitespace()
                .any(|word| word.trim_end_matches(']') == cited),
            "{}",
            digest.body
        );
    }
}

#[tokio::test]
async fn oap9_inbox_order_follows_ids_when_digests_follow_a_question() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.push(&entry("e0", 0)).await;
    let ask = h.ask("d", "question").await;
    let mut after_ask = Vec::new();
    for n in 0..30_u32 {
        h.at(i64::from(n / 8) * 60_000).await;
        h.push(&entry(&format!("f{}", n % 2 + 10 * (n / 2)), n))
            .await;
        let queue = h.queue();
        let mut sorted = queue.clone();
        sorted.sort_unstable();
        assert_eq!(queue, sorted, "after push {n}");
        assert!(queue.contains(&ask.id), "after push {n}");
        let all = h.all().await;
        let own = all.iter().find(|m| m.id == ask.id).unwrap();
        assert_eq!(own.status, MessageStatus::Pending, "after push {n}");
        after_ask = all
            .into_iter()
            .filter(|m| {
                m.id > ask.id && m.status == MessageStatus::Pending && m.from == Actor::daemon()
            })
            .map(|m| m.id)
            .collect();
    }
    assert!(!after_ask.is_empty());
}

#[tokio::test]
async fn oap9_one_kind_change_after_a_question_is_one_note() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    h.push(&entry("e0", 0)).await;
    let ask = h.ask("d", "question").await;
    let mut changed = entry("f0", 1);
    changed.kind = Kind::NeedsYou;
    h.push(&changed).await;
    let after: Vec<_> = h
        .standing()
        .await
        .into_iter()
        .filter(|m| m.id > ask.id)
        .collect();
    assert_eq!(after.len(), 1, "one note after the ask, not two");
    let all = h.all().await;
    let own = all.iter().find(|m| m.id == ask.id).unwrap();
    assert_eq!(own.status, MessageStatus::Pending);
}

#[tokio::test]
async fn oap11_the_roll_up_merges_no_message_and_moves_no_holder() {
    let dir = tempfile::tempdir().unwrap();
    let h = Pushes::new(dir.path());
    let first = h.ask("d", "question").await;
    let second = h.ask("e", "question").await;
    let all = h.all().await;
    for (sent, holder) in [(&first, "d"), (&second, "e")] {
        let own = all.iter().find(|m| m.id == sent.id).unwrap();
        assert_eq!(own.from, agent(holder));
        assert_eq!(own.kind, sent.kind);
        assert_eq!(own.body, sent.body);
        assert_eq!(own.status, MessageStatus::Pending);
    }
    assert_ne!(first.id, second.id);
}
