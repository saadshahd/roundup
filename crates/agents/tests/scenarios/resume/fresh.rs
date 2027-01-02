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

    async fn until_attempt_after(&self, node: &RailNode) {
        while Some(self.attempt(&node.id).await.as_str()) == node.attempt().as_deref() {
            tokio::task::yield_now().await;
        }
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

    let resuming = f.resume(&node.id);
    let signalled = async {
        f.until_attempt_after(&node).await;
        f.unprompted_session_start(&node.id, OTHER_CONVERSATION, "startup")
            .await
            .unwrap();
        assert_eq!(f.until_inbox(2).await[1].1, first);
        crate::steer::signal(&f, &node.id, "UserPromptSubmit").await;
    };
    let (resumed, ()) = tokio::join!(resuming, signalled);
    let resumed = resumed.unwrap();

    assert_ne!(resumed.attempt(), node.attempt());
    assert_eq!(resumed.worktree(), node.worktree());
    assert!(resumed.terminal_id().is_some());
    let argv = crate::common::until_file(&f.dir.path().join("argv.txt")).await;
    assert!(!argv.contains("--resume"), "{argv}");
    let tree = f.tree().await;
    let node = tree.iter().find(|n| n.id == node.id).unwrap();
    assert_eq!(node.base.name, "builder");
}

#[tokio::test]
async fn rd11831e_a_fresh_start_takes_back_the_first_order_still_on_its_way() {
    let f = Fixture::running("sleep 30");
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

    let signalled = async {
        f.until_attempt_after(&node).await;
        let withdrawn = std::fs::read_to_string(f.dir.path().join(crate::common::WITHDRAWN));
        assert_eq!(withdrawn.unwrap(), node.id);
        f.unprompted_session_start(&node.id, OTHER_CONVERSATION, "startup")
            .await
            .unwrap();
        f.until_inbox(2).await;
        crate::steer::signal(&f, &node.id, "UserPromptSubmit").await;
    };
    let (resumed, ()) = tokio::join!(f.resume(&node.id), signalled);
    resumed.unwrap();
}

#[tokio::test]
async fn u8825b_a_workstream_with_no_saved_conversation_starts_fresh() {
    for (method, params) in [("agent.resume", json!({})), ("rail.startDoor", json!({}))] {
        let f = Fixture::running("echo \"$@\" >> \"$(dirname \"$0\")/argv.txt\"; sleep 30");
        let id = f.workstream("team", None).await;
        let started = super::door::start_door(&f, &id).await.unwrap();
        f.unprompted_session_start(&id, CONVERSATION, "startup")
            .await
            .unwrap();
        crate::common::until_file(&f.dir.path().join("argv.txt")).await;
        f.call("agent.stop", json!({"id": id})).await.unwrap();
        std::fs::remove_file(f.dir.path().join("argv.txt")).unwrap();

        let mut params = params;
        params["id"] = json!(id);
        let node: RailNode = serde_json::from_value(f.call(method, params).await.unwrap()).unwrap();

        assert_ne!(node.attempt(), started.attempt(), "{method}");
        let argv = crate::common::until_file(&f.dir.path().join("argv.txt")).await;
        assert!(!argv.contains("--resume"), "{method}: {argv}");
    }
}
