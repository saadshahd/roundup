#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::sync::Arc;
use std::time::Duration;

use serde_json::json;

fn line(agent: &str) -> String {
    let id = format!("{agent}:1");
    json!({
        "id": id, "method": "agent.signal",
        "params": {"id": agent, "attempt": "1", "payload": {"hook_event_name": "Stop"}, "report": id},
    })
    .to_string()
}

#[tokio::test]
async fn sp8684j_an_old_socket_path_queue_is_drained() {
    let dir = tempfile::tempdir().unwrap();
    let (root, old) = (dir.path().join("rupq"), dir.path().join("old.sock"));
    let (daemon, _watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    let daemon = Arc::new(daemon);
    assert!(rupd::drain::serve_old_path(&daemon, &root, old.clone()).await);
    let user = rpc::Client::connect(&old).await.unwrap();
    user.request("rail.createWorkstream", json!({"name": "team"}))
        .await
        .unwrap();
    let queue = rpc::spool::queue(&root, &old);
    rpc::spool::append(&queue, "gone:1", &line("gone")).unwrap();

    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..100 {
        tick.tick().await;
        if rpc::spool::pending(&queue).unwrap().is_empty() {
            return;
        }
    }
    panic!("the old path's queue kept its item");
}

#[tokio::test]
async fn sp8684j_an_unbound_old_path_starts_no_drain() {
    let dir = tempfile::tempdir().unwrap();
    let root = dir.path().join("rupq");
    let (daemon, _watchers) = rupd::Daemon::open(&dir.path().join(".roundup")).unwrap();
    let missing = dir.path().join("no-such-dir").join("old.sock");
    let queue = rpc::spool::queue(&root, &missing);
    rpc::spool::append(&queue, "gone:1", &line("gone")).unwrap();

    assert!(!rupd::drain::serve_old_path(&Arc::new(daemon), &root, missing).await);
    tokio::time::sleep(Duration::from_millis(400)).await;
    assert_eq!(rpc::spool::pending(&queue).unwrap().len(), 1);
}
