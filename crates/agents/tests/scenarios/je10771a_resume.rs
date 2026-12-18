use std::sync::Arc;

use contracts::agent::RailNode;
use rpc::Module;
use serde_json::json;

use crate::common::Fixture;
use crate::resume::{CONVERSATION, agent_ctx};

#[tokio::test]
async fn je10771a_an_ended_job_with_unpushed_commits_resumes() {
    let f = Fixture::in_git_project("sleep 30", agents::worktree::Git::from_env());
    let door = f.workstream("Door", None).await;
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let node: RailNode = serde_json::from_value(
        f.call(
            "agent.spawn",
            json!({"parent": door, "cwd": cwd, "worktree": {"branch": "job"}}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let tree = node.worktree().unwrap().path;
    let committed = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "unpushed",
        ])
        .current_dir(&tree)
        .status()
        .unwrap();
    assert!(committed.success());
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let f = Arc::new(f.reopen());
    let before = f.attempt(&node.id).await;
    let pending = {
        let f = Arc::clone(&f);
        let (id, door) = (node.id.clone(), door.clone());
        tokio::spawn(async move {
            f.agents
                .call(&agent_ctx(&f, &door), "agent.resume", json!({"id": id}))
                .await
        })
    };
    f.until_attempt_changed(&node.id, &before).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();

    let resumed: RailNode = serde_json::from_value(pending.await.unwrap().unwrap()).unwrap();

    assert_eq!(resumed.id, node.id);
    assert_eq!(resumed.worktree().unwrap().path, tree);
}
