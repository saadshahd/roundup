#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::{BOUND, Run};
use rpc::Client;
use serde_json::{Value, json};

#[tokio::test]
async fn cc7_a_child_has_enter_worktree() {
    let run = Run::start().await;
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let node = caller
        .request(
            "agent.spawn",
            json!({"name":"job","cwd":run.dir.path(),"role":"job"}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap();
    let log = run.dir.path().join(format!("launches-{id}.jsonl"));
    let line = tokio::time::timeout(BOUND, async {
        loop {
            if let Some(line) = std::fs::read_to_string(&log)
                .ok()
                .and_then(|text| text.lines().next().map(str::to_owned))
            {
                return line;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the child starts");
    let launch: Value = serde_json::from_str(&line).unwrap();
    let argv = launch["argv"].as_array().unwrap();
    for flag in ["--tools", "--strict-mcp-config"] {
        assert!(!argv.iter().any(|arg| arg == flag), "{flag}: {argv:?}");
    }
    assert!(argv.iter().any(|arg| arg == "--mcp-config"));
}
