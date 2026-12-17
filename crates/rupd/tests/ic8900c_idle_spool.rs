#![allow(clippy::unwrap_used, clippy::expect_used, clippy::indexing_slicing)]

use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, Instant};

use parking_lot::Mutex;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::UnixListener;
use tokio::sync::Notify;

fn paths(dir: &Path) -> (std::path::PathBuf, std::path::PathBuf) {
    (dir.join("rupq"), dir.join("rupd.sock"))
}

fn spool(root: &Path, socket: &Path, id: &str) {
    let line = json!({"id": id, "method": "agent.signal", "params": {"report": id}});
    rpc::spool::append(&rpc::spool::queue(root, socket), id, &line.to_string()).unwrap();
}

fn daemon(socket: &Path) -> (Arc<Mutex<Vec<String>>>, Arc<Notify>) {
    let listener = UnixListener::bind(socket).unwrap();
    let applied = Arc::new(Mutex::new(Vec::new()));
    let seen = Arc::clone(&applied);
    let arrived = Arc::new(Notify::new());
    let signal = Arc::clone(&arrived);
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = Arc::clone(&seen);
            let signal = Arc::clone(&signal);
            tokio::spawn(async move {
                let mut lines = BufReader::new(stream).lines();
                let _identify = lines.next_line().await.unwrap().unwrap();
                let call: Value =
                    serde_json::from_str(&lines.next_line().await.unwrap().unwrap()).unwrap();
                seen.lock()
                    .push(call["params"]["report"].as_str().unwrap().to_owned());
                signal.notify_one();
                let reply = json!({"jsonrpc": "2.0", "id": 2, "result": null});
                let _ = lines
                    .get_mut()
                    .write_all(format!("{reply}\n").as_bytes())
                    .await;
            });
        }
    });
    (applied, arrived)
}

async fn settle() {
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
    std::thread::sleep(Duration::from_millis(50));
    for _ in 0..10 {
        tokio::task::yield_now().await;
    }
}

#[tokio::test(start_paused = true)]
async fn ic8900c_an_idle_spool_is_not_scanned() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = paths(dir.path());
    tokio::spawn(rupd::drain::run(root.clone(), socket.clone()));
    settle().await;
    for _ in 0..7 {
        tokio::time::advance(Duration::from_secs(10)).await;
        settle().await;
    }
    let queue = rpc::spool::queue(&root, &socket);
    let before = rupd::drain::scans(&queue);
    for _ in 0..6 {
        tokio::time::advance(Duration::from_secs(10)).await;
        settle().await;
    }
    let scans = rupd::drain::scans(&queue) - before;
    assert!((1..=2).contains(&scans), "{scans} scans in 60 s");
}

#[tokio::test]
async fn ic8900c_an_item_is_applied_within_100_ms_and_once() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = paths(dir.path());
    let (applied, arrived) = daemon(&socket);
    tokio::spawn(rupd::drain::run(root.clone(), socket.clone()));
    tokio::time::sleep(Duration::from_millis(300)).await;
    let landed = Instant::now();
    spool(&root, &socket, "a1:1");
    tokio::time::timeout(Duration::from_secs(2), arrived.notified())
        .await
        .expect("never applied");
    assert!(landed.elapsed() < Duration::from_millis(100));
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(*applied.lock(), vec!["a1:1".to_owned()]);
    assert!(
        rpc::spool::pending(&rpc::spool::queue(&root, &socket))
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn ic8900c_a_dropped_event_is_repaired_in_30_s() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = paths(dir.path());
    let (applied, _) = daemon(&socket);
    tokio::spawn(rupd::drain::run_repair_only(root.clone(), socket.clone()));
    settle().await;
    spool(&root, &socket, "a1:1");
    tokio::time::advance(Duration::from_secs(29)).await;
    settle().await;
    assert!(applied.lock().is_empty(), "no event, no pass before 30 s");
    tokio::time::advance(Duration::from_secs(2)).await;
    settle().await;
    assert_eq!(*applied.lock(), vec!["a1:1".to_owned()]);
}

#[tokio::test]
async fn ic8900h_scan_count_is_per_drain() {
    let dir = tempfile::tempdir().unwrap();
    let (root, socket) = paths(dir.path());
    let other = tempfile::tempdir().unwrap();
    let (other_root, other_socket) = paths(other.path());
    let queue = rpc::spool::queue(&root, &socket);
    let other_queue = rpc::spool::queue(&other_root, &other_socket);
    tokio::spawn(rupd::drain::run(other_root, other_socket));
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert!(rupd::drain::scans(&other_queue) >= 1);
    assert_eq!(rupd::drain::scans(&queue), 0);
}
