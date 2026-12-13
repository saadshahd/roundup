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

async fn agent(user: &Client, id: &str) -> Value {
    let tree = user.request("rail.tree", Value::Null).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id)
        .unwrap()
        .clone()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a8666a_rail_tree_carries_card_asks() {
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
    let spawned = user
        .request(
            "agent.spawn",
            json!({"cwd": dir.path(), "prompt": null, "parent": null}),
        )
        .await
        .unwrap();
    let id = spawned["id"].as_str().unwrap();
    let attempt = spawned["attempt"].clone();
    assert!(agent(&user, id).await.get("card_asks").is_none());

    let reply = "Done.\n\n```card\nasks:\n  - ask: land it\n    where: \"#12\"\n```\n";
    user.request(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": {"hook_event_name": "Stop",
            "session_id": "5d1ae2a4-0000-4000-8000-000000000001", "prompt_id": "t1",
            "last_assistant_message": reply}}),
    )
    .await
    .unwrap();
    assert_eq!(
        agent(&user, id).await["card_asks"],
        json!([{"ask": "land it", "where": "#12", "state": "open"}])
    );
}
