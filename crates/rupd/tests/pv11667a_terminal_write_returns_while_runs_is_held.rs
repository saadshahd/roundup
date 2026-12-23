use crate::in_process;
use in_process::{KEEPS_WHAT_IT_IS_TOLD, Served};
use std::time::{Duration, Instant};

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

#[expect(
    clippy::disallowed_methods,
    reason = "the test holds the runs lock on a thread of its own; a lane would share it"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn pv11667a_a_terminal_write_returns_while_runs_is_held() {
    let dir = tempfile::tempdir().unwrap();
    let served = Served::start(dir.path(), KEEPS_WHAT_IT_IS_TOLD, || 1).await;
    let node = served
        .call("agent.spawn", json!({"name":"typed to","cwd":dir.path()}))
        .await;
    let terminal = node["terminal_id"].clone();
    let (held, holding) = std::sync::mpsc::channel::<()>();
    let daemon = std::sync::Arc::clone(&served.daemon);
    let holder = std::thread::spawn(move || {
        daemon.while_taking_runs(|| {
            held.send(()).unwrap();
            std::thread::sleep(Duration::from_secs(1));
        });
    });
    holding.recv().unwrap();

    let started = Instant::now();
    served
        .call(
            "terminal.write",
            json!({"id": terminal, "data": STANDARD.encode(b"k")}),
        )
        .await;
    let took = started.elapsed();
    holder.join().unwrap();

    assert!(took < Duration::from_millis(16), "write took {took:?}");
    let asked = dir.path().join("asked");
    let reached = tokio::time::timeout(Duration::from_secs(5), async {
        let mut every = tokio::time::interval(Duration::from_millis(20));
        while std::fs::read(&asked).unwrap_or_default() != b"k" {
            every.tick().await;
        }
    })
    .await;
    assert!(reached.is_ok(), "the bytes reached the Terminal");
}
