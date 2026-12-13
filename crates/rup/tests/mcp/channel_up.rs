use std::time::Duration;

use serde_json::json;

use super::{BOUND, fake_daemon, spawn_shim};

#[tokio::test]
async fn a26c_channel_up_follows_the_first_tools_list() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut requests = fake_daemon(
        &socket,
        &[
            "daemon.identify",
            "agent.channelUp",
            "rail.tree",
            "todo.list",
        ],
    );
    let shim = spawn_shim(&socket, "a1").await;
    let mut seen = Vec::new();
    while let Ok(Some(request)) =
        tokio::time::timeout(Duration::from_millis(300), requests.recv()).await
    {
        seen.push(request["method"].as_str().unwrap().to_owned());
    }
    assert!(!seen.contains(&"agent.channelUp".to_owned()), "{seen:?}");
    shim.client.list_all_tools().await.unwrap();
    shim.call("todo_list", json!({})).await;
    loop {
        let request = tokio::time::timeout(BOUND, requests.recv())
            .await
            .unwrap()
            .unwrap();
        match request["method"].as_str().unwrap() {
            "agent.channelUp" => break,
            "todo.list" => panic!("a tool call was served before channelUp"),
            _ => {}
        }
    }
}

#[tokio::test]
async fn a26c_no_tools_list_sends_no_channel_up() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut requests = fake_daemon(&socket, &["daemon.identify", "rail.tree"]);
    let _shim = spawn_shim(&socket, "a1").await;
    while let Ok(Some(request)) =
        tokio::time::timeout(Duration::from_millis(500), requests.recv()).await
    {
        assert_ne!(request["method"], "agent.channelUp");
    }
}
