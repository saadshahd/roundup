use super::*;

impl Fixture {
    pub(crate) async fn unprompted_session_start(
        &self,
        id: &str,
        conversation: &str,
        source: &str,
    ) -> Result<Value, rpc::RpcError> {
        let attempt = self.attempt(id).await;
        let payload = json!({"hook_event_name": "SessionStart", "session_id": conversation, "source": source});
        self.agents
            .call(
                &self.ctx(),
                "agent.signal",
                json!({"id": id, "attempt": attempt, "payload": payload}),
            )
            .await
    }
}

#[tokio::test]
async fn u8825b_a_resume_with_no_saved_conversation_starts_fresh_with_the_order() {
    let f = Fixture::running("echo \"$@\" >> \"$(dirname \"$0\")/argv.txt\"; sleep 30");
    let order = json!({"kind": "work", "ask": "fix the build", "limits": []});
    let spawned = f
        .call(
            "agent.spawn",
            json!({"cwd": f.dir.path(), "parent": null, "order": order, "name": "builder"}),
        )
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(spawned).unwrap();
    f.unprompted_session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let first = f.until_inbox(1).await[0].1.clone();
    crate::common::until_file(&f.dir.path().join("argv.txt")).await;
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    std::fs::remove_file(f.dir.path().join("argv.txt")).unwrap();

    let resumed = f.resume(&node.id).await.unwrap();

    assert_ne!(resumed.attempt(), node.attempt());
    assert_eq!(resumed.worktree(), node.worktree());
    assert!(resumed.terminal_id().is_some());
    f.unprompted_session_start(&node.id, OTHER_CONVERSATION, "startup")
        .await
        .unwrap();
    assert_eq!(f.until_inbox(2).await[1].1, first);
    let argv = crate::common::until_file(&f.dir.path().join("argv.txt")).await;
    assert!(!argv.contains("--resume"), "{argv}");
    crate::steer::signal(&f, &node.id, "UserPromptSubmit").await;
    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == node.id).unwrap();
    assert_eq!(node.base.name, "builder");
}

#[tokio::test]
async fn r8883g_a_resume_leaves_a_waiting_first_order_to_its_message() {
    let f = Fixture::running_wired("sleep 30", agents::Quiet::default().with_waiting_messages());
    let order = json!({"kind": "work", "ask": "fix the build", "limits": []});
    let spawned = f
        .call(
            "agent.spawn",
            json!({"cwd": f.dir.path(), "parent": null, "order": order, "name": "builder"}),
        )
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(spawned).unwrap();
    f.unprompted_session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.until_inbox(1).await;
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    db.execute(
        "UPDATE instruction_deliveries SET state='uncertain', stored=7 WHERE first=1",
        [],
    )
    .unwrap();

    f.resume(&node.id).await.unwrap();

    let firsts: i64 = db
        .query_row(
            "SELECT count(*) FROM instruction_deliveries WHERE first=1",
            [],
            |row| row.get(0),
        )
        .unwrap();
    assert_eq!(firsts, 1);
}
