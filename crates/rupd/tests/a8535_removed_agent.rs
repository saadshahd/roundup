#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;
use std::sync::Arc;

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;

fn queue(root: &Path) -> std::path::PathBuf {
    rpc::spool::queue(root, &root.with_file_name("rupd.sock"))
}

fn spool(root: &Path, ids: &[&str]) {
    for id in ids {
        let line = json!({"id": id, "method": "agent.signal", "params": {"report": id}});
        rpc::spool::append(&queue(root), id, &line.to_string()).unwrap();
    }
}

fn daemon(
    socket: &Path,
    nodes: Vec<&'static str>,
    refuse: impl Fn(&str) -> Option<Value> + Send + Sync + 'static,
) -> Arc<Mutex<Vec<String>>> {
    let listener = UnixListener::bind(socket).unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let (log, refuse) = (Arc::clone(&seen), Arc::new(refuse));
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (log, refuse, nodes) = (Arc::clone(&log), Arc::clone(&refuse), nodes.clone());
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                let _identify = lines.next_line().await.unwrap().unwrap();
                let call: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                let reply = if call["method"] == "rail.tree" {
                    let tree: Vec<Value> = nodes
                        .iter()
                        .map(|spec| match spec.split_once('/') {
                            Some((id, kind)) => json!({"id": id, "status": {"kind": kind}}),
                            None => json!({"id": spec}),
                        })
                        .collect();
                    json!({"jsonrpc": "2.0", "id": 2, "result": tree})
                } else {
                    let report = call["params"]["report"].as_str().unwrap().to_owned();
                    log.lock().push(report.clone());
                    match refuse(&report) {
                        Some(error) => json!({"jsonrpc": "2.0", "id": 2, "error": error}),
                        None => json!({"jsonrpc": "2.0", "id": 2, "result": null}),
                    }
                };
                let _ = lines
                    .get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await;
            });
        }
    });
    seen
}

#[tokio::test]
async fn a8535a_a_removed_agents_lines_are_dropped() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:7", "a1:8", "b2:3"]);
    let seen = daemon(&socket, vec!["b2"], |report| {
        report.starts_with("a1:").then(
            || json!({"code": rpc::code::NOT_FOUND, "message": "not found: an Agent that is gone"}),
        )
    });

    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 3);
    assert!(rpc::spool::pending(&queue(&root)).unwrap().is_empty());
    assert!(seen.lock().contains(&"b2:3".to_owned()));

    let before = seen.lock().len();
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 0);
    assert_eq!(seen.lock().len(), before);
}

#[tokio::test]
async fn a8535b_a_refused_line_other_than_a_removed_agent_stays() {
    for error in [json!({"code": -32603, "message": "the method failed"})] {
        let dir = tempfile::tempdir().unwrap();
        let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
        spool(&root, &["a1:7", "a1:8"]);
        daemon(&socket, vec!["b2"], move |_| Some(error.clone()));

        assert_eq!(rupd::drain::drain_once(&root, &socket).await, 0);
        assert_eq!(rpc::spool::pending(&queue(&root)).unwrap().len(), 2);
    }

    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:7", "a1:8"]);
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 0);
    assert_eq!(rpc::spool::pending(&queue(&root)).unwrap().len(), 2);
}

#[tokio::test]
async fn a8551a_a_line_for_an_unlisted_live_agent_stays() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["c3:4", "c3:5"]);
    daemon(&socket, vec![], |_| {
        Some(json!({"code": rpc::code::NOT_FOUND, "message": "not found: agent c3"}))
    });

    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 0);
    assert_eq!(rpc::spool::pending(&queue(&root)).unwrap().len(), 2);
}

#[tokio::test]
async fn a8551b_a_line_is_dropped_only_after_the_rail_has_listed() {
    for (nodes, left) in [(vec!["b2"], 0), (vec![], 1)] {
        let dir = tempfile::tempdir().unwrap();
        let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
        spool(&root, &["a1:7"]);
        daemon(&socket, nodes, |_| {
            Some(
                json!({"code": rpc::code::NOT_FOUND, "message": "not found: an Agent that is gone"}),
            )
        });

        rupd::drain::drain_once(&root, &socket).await;
        assert_eq!(rpc::spool::pending(&queue(&root)).unwrap().len(), left);
    }
}

#[tokio::test]
async fn sp8684k_a_line_for_an_ended_agent_is_sent_once() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:7", "b2:3"]);
    let seen = daemon(&socket, vec!["a1/done", "b2/working"], |_| {
        Some(json!({"code": rpc::code::NOT_FOUND, "message": "not found: has ended"}))
    });

    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 1);
    assert_eq!(rpc::spool::pending(&queue(&root)).unwrap().len(), 1);
    rupd::drain::drain_once(&root, &socket).await;
    let sent = seen.lock().clone();
    assert_eq!(sent.iter().filter(|id| *id == "a1:7").count(), 1);
    assert_eq!(sent.iter().filter(|id| *id == "b2:3").count(), 2);
}
