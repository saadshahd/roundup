#![allow(clippy::disallowed_methods)]
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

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

async fn hold(slow: Duration) {
    tokio::time::sleep(slow).await;
}

fn daemon(socket: &Path, slow: Duration) -> Arc<Mutex<Vec<String>>> {
    let listener = UnixListener::bind(socket).unwrap();
    let applied = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&applied);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = Arc::clone(&seen);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                let _identify = lines.next_line().await.unwrap().unwrap();
                let call: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                let report = call["params"]["report"].as_str().unwrap().to_owned();
                if report.starts_with("a1:") {
                    hold(slow).await;
                }
                seen.lock().push(report);
                let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
                lines
                    .get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await
                    .unwrap();
            });
        }
    });
    applied
}

#[tokio::test]
async fn a8473b_a_drain_applies_each_line_once_in_seq_order() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:7", "b2:3", "a1:8"]);
    let applied = daemon(&socket, Duration::from_millis(300));

    let started = Instant::now();
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 3);
    assert!(started.elapsed() >= Duration::from_millis(600));
    let applied = applied.lock().clone();
    assert_eq!(applied[0], "b2:3");
    let a1: Vec<_> = applied.iter().filter(|r| r.starts_with("a1:")).collect();
    assert_eq!(a1, ["a1:7", "a1:8"]);

    assert_eq!(
        rupd::drain::drain_once(&root, &socket).await,
        0,
        "a line is applied once"
    );
    assert_eq!(applied.len(), 3);
}

#[tokio::test]
async fn a8473b_a_restart_mid_drain_repeats_no_line() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:1", "a1:2"]);

    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 0);
    assert_eq!(rpc::spool::pending(&queue(&root)).unwrap().len(), 2);

    rpc::spool::remove(&queue(&root), "a1:1").unwrap();
    let applied = daemon(&socket, Duration::ZERO);
    assert_eq!(rupd::drain::drain_once(&root, &socket).await, 1);
    assert_eq!(*applied.lock(), ["a1:2"]);
}

#[tokio::test]
async fn sp8684l_what_hooks_left_for_the_daemon_before_is_heard_by_the_next_one() {
    let dir = tempfile::tempdir().unwrap();
    let (root, former) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:1"]);
    let now = dir.path().join("now.sock");
    let applied = daemon(&now, Duration::ZERO);
    let own = json!({"id": "a1:2", "method": "agent.signal", "params": {"report": "a1:2"}});
    rpc::spool::append(&rpc::spool::queue(&root, &now), "a1:2", &own.to_string()).unwrap();

    tokio::spawn(rupd::drain::run_after(root.clone(), now, vec![former]));
    let mut look = tokio::time::interval(Duration::from_millis(10));
    tokio::time::timeout(Duration::from_secs(3), async {
        while applied.lock().len() < 2 {
            look.tick().await;
        }
    })
    .await
    .expect("both queues reach the Daemon");
    assert_eq!(*applied.lock(), ["a1:1", "a1:2"]);
    assert!(rpc::spool::pending(&queue(&root)).unwrap().is_empty());
}

fn owner(
    socket: &Path,
    owns: &'static [&'static str],
    held: Option<Arc<tokio::sync::Notify>>,
) -> tokio::sync::mpsc::UnboundedReceiver<String> {
    let listener = UnixListener::bind(socket).unwrap();
    let (arrived, seen) = tokio::sync::mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let (arrived, held) = (arrived.clone(), held.clone());
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                let _identify = lines.next_line().await.unwrap().unwrap();
                let call: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                let report = call["params"]["report"].as_str().unwrap().to_owned();
                let reply = if owns.iter().any(|agent| report.starts_with(agent)) {
                    let slow = report.starts_with("a1:");
                    arrived.send(report).unwrap();
                    if let (Some(held), true) = (&held, slow) {
                        held.notified().await;
                    }
                    json!({"jsonrpc": "2.0", "id": 2, "result": null})
                } else {
                    json!({"jsonrpc": "2.0", "id": 2, "error": {"code": -32004, "message": "not found"}})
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
async fn a8473b_a_slow_agent_holds_only_its_own_lines() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    spool(&root, &["a1:1", "a1:2"]);
    let held = Arc::new(tokio::sync::Notify::new());
    let mut arrived = owner(&socket, &["a1:", "b2:"], Some(Arc::clone(&held)));
    tokio::spawn(rupd::drain::run(root.clone(), socket.clone()));
    let next = async |arrived: &mut tokio::sync::mpsc::UnboundedReceiver<String>| {
        tokio::time::timeout(Duration::from_secs(3), arrived.recv())
            .await
            .expect("the line reaches the Daemon")
            .unwrap()
    };

    assert_eq!(next(&mut arrived).await, "a1:1");
    spool(&root, &["b2:1", "b2:2"]);
    assert_eq!(next(&mut arrived).await, "b2:1");
    assert_eq!(next(&mut arrived).await, "b2:2");

    held.notify_one();
    assert_eq!(next(&mut arrived).await, "a1:2");
    held.notify_one();
}

#[tokio::test]
async fn a8473s_a_report_is_applied_at_once_with_no_file_watch() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    let listener = UnixListener::bind(&socket).unwrap();
    let queue = rpc::spool::queue(&root, &socket);
    tokio::spawn(rupd::drain::run_unwatched(root, socket));
    tokio::time::sleep(Duration::from_millis(300)).await;
    for seq in 1..=3 {
        let id = format!("a1:{seq}");
        let line = json!({"id": id, "method": "agent.signal", "params": {"report": id}});
        let landed = Instant::now();
        rpc::spool::append(&queue, &id, &line.to_string()).unwrap();
        let (stream, _) = tokio::time::timeout(Duration::from_secs(5), listener.accept())
            .await
            .expect("the drain never woke")
            .unwrap();
        assert!(landed.elapsed() < Duration::from_secs(1));
        let mut lines = BufReader::new(stream).lines();
        let _identify = lines.next_line().await.unwrap().unwrap();
        let call: Value = serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
        assert_eq!(call["params"]["report"], id.as_str());
        let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
        lines
            .get_mut()
            .write_all(format!("{reply}\n").as_bytes())
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn a8473r_an_item_a_power_loss_emptied_is_removed_and_the_next_applies() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = (dir.path().join("rupq"), dir.path().join("rupd.sock"));
    let listener = UnixListener::bind(&socket).unwrap();
    let queue = rpc::spool::queue(&root, &socket);
    rpc::spool::append(&queue, "a1:1", "").unwrap();
    rpc::spool::append(
        &queue,
        "a1:2",
        r#"{"id":"a1:2","method":"agent.signal","params":{}}"#,
    )
    .unwrap();
    let drained = tokio::spawn(async move { rupd::drain::drain_once(&root, &socket).await });
    tokio::time::timeout(Duration::from_secs(5), listener.accept())
        .await
        .expect("the empty item held its Agent's queue")
        .unwrap();
    drained.abort();
    assert!(!queue.join("a1:1").exists());
}
