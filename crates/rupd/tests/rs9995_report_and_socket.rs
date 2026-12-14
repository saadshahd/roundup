#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use rpc::Client;
use serde_json::json;
use std::sync::Arc;
use std::time::Duration;

#[tokio::test]
async fn rs9995b_a_deleted_socket_file_is_rebound_at_the_same_path() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("rupd.sock");
    let (daemon, _watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let daemon = Arc::new(daemon);
    tokio::spawn(rupd::accept(listener, Arc::clone(&daemon)));
    tokio::spawn(rupd::keep_bound(
        path.clone(),
        Arc::clone(&daemon),
        Duration::from_millis(50),
    ));
    let before = Client::connect(&path).await.unwrap();
    before
        .request("rail.createWorkstream", json!({"name":"team"}))
        .await
        .unwrap();
    std::fs::remove_file(&path).unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            tick.tick().await;
            if let Ok(client) = Client::connect(&path).await
                && let Ok(tree) = client.request("rail.tree", json!({})).await
            {
                assert!(tree.to_string().contains("team"));
                break;
            }
        }
    })
    .await
    .unwrap();
}
