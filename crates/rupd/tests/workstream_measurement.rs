#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use rpc::{Client, code};
use serde_json::json;
use std::sync::Arc;
use tokio::net::UnixListener;

async fn serve(dir: &std::path::Path) -> Client {
    let (daemon, watchers) = rupd::Daemon::open(dir).unwrap();
    let daemon = Arc::new(daemon);
    let socket = dir.join("rupd.sock");
    tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::clone(&daemon),
        watchers,
    ));
    Client::connect(&socket).await.unwrap()
}

#[tokio::test]
async fn u4454c_the_daemon_serves_no_measurement_summary() {
    let dir = tempfile::tempdir().unwrap();
    let client = serve(dir.path()).await;
    for method in ["project.measurementSummary", "project.measurements"] {
        let refusal = client.request(method, json!({})).await.unwrap_err();
        assert_eq!(refusal.code, code::METHOD_NOT_FOUND, "{method}");
    }
}
