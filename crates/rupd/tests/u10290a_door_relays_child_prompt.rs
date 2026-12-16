#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::{Path, PathBuf};

use rpc::Client;
use serde_json::{Value, json};

async fn kind(user: &Client, id: &str) -> Value {
    let tree = user.request("rail.tree", Value::Null).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()["status"]["kind"]
        .clone()
}

async fn attempt_of(user: &Client, id: &str) -> Value {
    let tree = user.request("rail.tree", Value::Null).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()["attempt"]
        .clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn u10290a_a_door_that_relays_the_child_prompt_leaves_the_child_alone_waiting() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = rupd.with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
    let daemon = rupd_harness::start(&rupd, dir.path(), true, |command| {
        command
            .current_dir(dir.path())
            .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
            .env("ROUNDUP_RUP_BIN", &rup)
            .env("ROUNDUP_CLAUDE_BIN", &fake)
            .env("ROUNDUP_DATA_DIR", data.path());
    });
    let user = Client::connect(&daemon.socket).await.unwrap();
    let door_id = user
        .request(
            "rail.createWorkstream",
            json!({"name": "work", "parent": null,
                "order": {"kind": "work", "ask": "What is this Workstream for?", "limits": []}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let door_id = door_id.as_str();
    user.request("rail.startDoor", json!({"id": door_id}))
        .await
        .unwrap();
    let child = user
        .request(
            "agent.spawn",
            json!({"cwd": dir.path(), "prompt": null, "parent": door_id}),
        )
        .await
        .unwrap();
    let child_id = child["id"].as_str().unwrap();

    user.request(
        "agent.signal",
        json!({"id": child_id, "attempt": child["attempt"], "payload": {
            "hook_event_name": "PermissionRequest", "tool_name": "Bash",
            "tool_input": {"command": "ls"}}}),
    )
    .await
    .unwrap();
    user.request(
        "agent.signal",
        json!({"id": door_id, "attempt": attempt_of(&user, door_id).await, "payload": {
            "hook_event_name": "Stop",
            "session_id": "5d1ae2a4-0000-4000-8000-000000000002", "prompt_id": "t1",
            "last_assistant_message":
                "Approve the Python script that lists git worktrees and branches in that Terminal?"}}),
    )
    .await
    .unwrap();

    assert_eq!(kind(&user, child_id).await, "needs-you");
    assert_eq!(kind(&user, door_id).await, "idle");
}
