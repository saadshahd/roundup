//! TS16 through a real Daemon with a fake `claude` whose first turn is held.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::{Path, PathBuf};
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(30);

async fn wake_notes(user: &Client, to: &str) -> usize {
    let listed = user
        .request("message.list", json!({ "to": to }))
        .await
        .unwrap();
    listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"].as_str().unwrap().starts_with("[wake]"))
        .count()
}

#[tokio::test]
async fn ts16_a_wake_on_a_starting_agent_waits_for_its_first_turn_to_end() {
    let dir = tempfile::tempdir().unwrap();
    let data = tempfile::tempdir().unwrap();
    let release = dir.path().join("release");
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
            .env("ROUNDUP_DATA_DIR", data.path())
            .env("FAKE_CLAUDE_HOLD_FIRST_TURN", &release)
            .env("FAKE_CLAUDE_PROMPT_LOG", dir.path().join("prompts.jsonl"))
            .env("ROUNDUP_CHANNEL_DEADLINE_MS", "100");
    });
    let user = Client::connect(&daemon.socket).await.unwrap();
    let spawn = |name: &str, prompt: &str| {
        user.request(
            "agent.spawn",
            json!({ "cwd": dir.path(), "name": name, "prompt": prompt }),
        )
    };
    let waiter = spawn("waiter", "wait").await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let child = spawn("held", "held: go").await.unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let as_waiter = Client::connect(&daemon.socket).await.unwrap();
    as_waiter
        .request(
            "daemon.identify",
            json!({ "actor": { "kind": "agent", "id": waiter, "parent": null } }),
        )
        .await
        .unwrap();
    let reply: Value = as_waiter
        .request("agent.wake", json!({ "ids": [child] }))
        .await
        .unwrap();
    assert_eq!(reply["fired"], false, "{reply}");
    assert_eq!(reply["why"], "already working", "{reply}");
    tokio::time::sleep(Duration::from_secs(2)).await;
    assert_eq!(wake_notes(&user, &waiter).await, 0);

    std::fs::write(&release, "").unwrap();
    let mut ticks = tokio::time::interval(Duration::from_millis(100));
    tokio::time::timeout(BOUND, async {
        while wake_notes(&user, &waiter).await == 0 {
            ticks.tick().await;
        }
    })
    .await
    .expect("the wake fires after the first turn");
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(wake_notes(&user, &waiter).await, 1);
}
