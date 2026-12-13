#![allow(clippy::unwrap_used, clippy::expect_used)]
use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use rpc::Client;
use serde_json::json;
use tokio::net::UnixListener;

#[tokio::test(flavor = "multi_thread")]
async fn pu3_an_agent_that_writes_no_note_keeps_running() {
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
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let (daemon, watchers) = rupd::test_support::daemon_with_clock(
        project,
        &project.join("data"),
        launcher,
        move || clock.load(Ordering::SeqCst),
    );
    let daemon = Arc::new(daemon);
    let socket = project.join("rupd.sock");
    let _server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::clone(&daemon),
        watchers,
    ));
    let mut client = Client::connect(&socket).await.unwrap();
    client.request("events.subscribe", ()).await.unwrap();
    let node = client
        .request("agent.spawn", json!({"name":"worker","cwd":project}))
        .await
        .unwrap();
    let (id, attempt) = (
        node["id"].as_str().unwrap().to_owned(),
        node["attempt"].clone(),
    );
    client
        .request(
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":{"hook_event_name":"Stop"}}),
        )
        .await
        .unwrap();
    let out = client
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([id]));
    let mut tick = tokio::time::interval(std::time::Duration::from_millis(50));
    let ended = tokio::time::timeout(std::time::Duration::from_secs(15), async {
        loop {
            let event = tokio::select! {
                event = client.next_event() => event.expect("connection open"),
                _ = tick.tick() => {
                    now.fetch_add(130_000, Ordering::SeqCst);
                    continue;
                }
            };
            let value = serde_json::to_value(&event).unwrap();
            if value["type"] == "agent.callItADay" || value.to_string().contains("\"kept\"") {
                return value;
            }
        }
    })
    .await
    .unwrap();
    let text = ended.to_string();
    assert!(text.contains(&format!("\"kept\":[\"{id}\"]")), "{text}");
    assert!(text.contains("\"stopped\":[]"), "{text}");
    let tree = client.request("rail.tree", ()).await.unwrap();
    let node = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(id))
        .unwrap()
        .clone();
    assert_ne!(node["status"]["kind"], "done", "{node}");
}
