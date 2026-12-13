#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use tokio::net::UnixListener;

fn line(agent: &str, seq: u32) -> String {
    let id = format!("{agent}:{seq}");
    json!({
        "id": id, "method": "agent.signal",
        "params": {"id": agent, "attempt": "1", "payload": {"hook_event_name": "Stop"}, "report": id},
    })
    .to_string()
}

async fn serve(dir: &Path, socket: &Path) {
    let (daemon, watchers) = rupd::Daemon::open(&dir.join(".roundup")).unwrap();
    tokio::spawn(rupd::serve(
        UnixListener::bind(socket).unwrap(),
        Arc::new(daemon),
        watchers,
    ));
    let user = rpc::Client::connect(socket).await.unwrap();
    user.request("rail.createWorkstream", json!({"name": "team"}))
        .await
        .unwrap();
}

#[tokio::test]
async fn sp8684d_a_line_the_real_daemon_refuses_for_a_gone_agent_leaves_the_spool() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    serve(dir.path(), &socket).await;
    let queue = rpc::spool::queue(&root, &socket);
    for (agent, seq) in [("356", 1), ("gone", 1)] {
        let item = format!("{agent}:{seq}");
        rpc::spool::append(&queue, &item, &line(agent, seq)).unwrap();
    }

    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 2);
    assert!(rpc::spool::pending(&queue).unwrap().is_empty());
}

#[tokio::test]
async fn sp8684d_a_dropped_line_is_logged_once() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    serve(dir.path(), &socket).await;
    let queue = rpc::spool::queue(&root, &socket);
    rpc::spool::append(&queue, "356:1", &line("356", 1)).unwrap();

    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 1);
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 0);
}
