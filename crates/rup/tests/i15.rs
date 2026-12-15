#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#![allow(dead_code)]

#[path = "e2e/daemon.rs"]
mod daemon;

use contracts::agent::RailNode;
use daemon::start;
use rpc::code;
use serde_json::json;

#[tokio::test]
async fn i15_closing_an_agents_terminal_points_to_agent_stop() {
    let project = start(&[]);
    let client = project.client().await;
    let node = project.spawn_agent(&client).await;
    let terminal = node.terminal_id().unwrap();
    let refused = client
        .request("terminal.close", json!({ "id": terminal }))
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
    assert!(refused.message.contains("Agent"));
    assert!(
        refused
            .message
            .contains(&format!("rup agent stop {}", node.id))
    );
    let tree: Vec<RailNode> = daemon::rail_tree(&client).await;
    assert!(tree.iter().any(|n| n.id == node.id));
}

#[tokio::test]
async fn i15_a_plain_ownerless_terminal_keeps_its_refusal() {
    let project = start(&[]);
    let client = project.client().await;
    let spawned = client
        .request(
            "terminal.spawn",
            json!({ "cwd": project.dir.path(), "command": ["/bin/sh", "-c", "sleep 30"], "env": {}, "cols": 80, "rows": 24 }),
        )
        .await
        .unwrap();
    let id = spawned["id"].as_str().unwrap();
    let refused = client
        .request("terminal.close", json!({ "id": id }))
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::INVALID_PARAMS);
    assert!(refused.message.contains("has no owner to close it"));
}
