use crate::in_process;
use in_process::{HOLDS_ITS_TERMINAL, Served, launcher};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use serde_json::json;

#[tokio::test(flavor = "multi_thread")]
async fn pu3_an_agent_that_writes_no_note_keeps_running() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let opened = rupd::test_support::daemon_with_receipt_bound(
        project,
        &project.join("data"),
        launcher(project, HOLDS_ITS_TERMINAL),
        move || clock.load(Ordering::SeqCst),
        std::time::Duration::from_millis(300),
    );
    let served = Served::serve(project, opened).await;
    let mut client = served.client;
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
    let ended = tokio::time::timeout(std::time::Duration::from_secs(90), async {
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
