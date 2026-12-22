#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{HOLDS_ITS_TERMINAL, Served};

use serde_json::{Value, json};

async fn kind(served: &Served, id: &str) -> Value {
    served.node(id).await.unwrap()["status"]["kind"].clone()
}

#[tokio::test]
async fn ts7_a_compaction_inside_a_turn_leaves_the_agent_working() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let served = Served::start(project, HOLDS_ITS_TERMINAL, || 1).await;
    let door = served.workstream("Ship").await;
    served.call("rail.startDoor", json!({"id":door})).await;
    let child = served
        .call(
            "agent.spawn",
            json!({"name":"worker","parent":door,"cwd":project}),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();

    let steps = [
        json!({"hook_event_name":"UserPromptSubmit","prompt_id":"p1"}),
        json!({"hook_event_name":"PreToolUse","tool_name":"Bash"}),
        json!({"hook_event_name":"PostCompact","trigger":"auto","compact_summary":"s"}),
        json!({"hook_event_name":"SessionStart","source":"compact"}),
        json!({"hook_event_name":"PostToolUse","tool_name":"Bash"}),
    ];
    for payload in steps {
        let event = payload["hook_event_name"].clone();
        served.signal(&child, payload).await;
        assert_eq!(kind(&served, &child).await, "working", "after {event}");
    }
    let digest = served.call("agent.digest", json!({"id":door})).await;
    assert_eq!(digest["children"][0]["kind"], "working", "{digest}");

    served
        .signal(&child, json!({"hook_event_name":"Stop","prompt_id":"p1"}))
        .await;
    assert_eq!(kind(&served, &child).await, "idle");
    served.stop().await;
}
