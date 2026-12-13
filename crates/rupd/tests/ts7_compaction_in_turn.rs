#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

struct Run {
    client: Client,
    door: String,
}

impl Run {
    async fn call(&self, method: &str, params: Value) -> Value {
        self.client.request(method, params).await.unwrap()
    }

    async fn kind(&self, id: &str) -> Value {
        let tree = self.call("rail.tree", Value::Null).await;
        let node = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone();
        node["status"]["kind"].clone()
    }

    async fn signal(&self, id: &str, payload: Value) {
        let tree = self.call("rail.tree", Value::Null).await;
        let attempt = tree
            .as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()["attempt"]
            .clone();
        self.call(
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":payload}),
        )
        .await;
    }
}

#[tokio::test]
async fn ts7_a_compaction_inside_a_turn_leaves_the_agent_working() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let fake = project.join("fake-claude");
    std::fs::write(&fake, "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nwhile read line; do :; done\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    let launcher = agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        project.join("claude.json"),
        rup,
        None,
    );
    let (daemon, watchers) =
        rupd::test_support::daemon_with_clock(project, &project.join("data"), launcher, || 1);
    let daemon = Arc::new(daemon);
    let socket = project.join("rupd.sock");
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::clone(&daemon),
        watchers,
    ));
    let mut run = Run {
        client: Client::connect(&socket).await.unwrap(),
        door: String::new(),
    };
    run.door = run
        .call("rail.createWorkstream", json!({"name":"Ship"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.call("rail.startDoor", json!({"id":run.door})).await;
    let child = run
        .call(
            "agent.spawn",
            json!({"name":"worker","parent":run.door,"cwd":project}),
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
        run.signal(&child, payload).await;
        assert_eq!(run.kind(&child).await, "working", "after {event}");
    }
    let digest = run.call("agent.digest", json!({"id":run.door})).await;
    assert_eq!(digest["children"][0]["kind"], "working", "{digest}");

    run.signal(&child, json!({"hook_event_name":"Stop","prompt_id":"p1"}))
        .await;
    assert_eq!(run.kind(&child).await, "idle");
    server.abort();
    daemon.stop_terminals().await.unwrap();
}
