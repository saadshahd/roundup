use crate::in_process;
use in_process::{HOLDS_ITS_TERMINAL, Served};
use std::time::Duration;

use base64::{Engine, engine::general_purpose::STANDARD};
use serde_json::json;

fn threads() -> usize {
    std::fs::read_to_string("/proc/self/status")
        .unwrap()
        .lines()
        .find_map(|line| line.strip_prefix("Threads:"))
        .unwrap()
        .trim()
        .parse()
        .unwrap()
}

#[expect(
    clippy::disallowed_methods,
    reason = "the test holds the runs lock on a thread of its own; a lane would share it"
)]
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn oc11668b_waiting_callers_add_no_threads() {
    let dir = tempfile::tempdir().unwrap();
    let served = Served::start(dir.path(), HOLDS_ITS_TERMINAL, || 1).await;
    let node = served
        .call("agent.spawn", json!({"name":"typed to","cwd":dir.path()}))
        .await;
    let terminal = node["terminal_id"].clone();
    let agent = std::sync::Arc::new(served.as_agent(node["id"].as_str().unwrap()).await);
    let before = threads();

    let (held, holding) = std::sync::mpsc::channel::<()>();
    let daemon = std::sync::Arc::clone(&served.daemon);
    let holder = std::thread::spawn(move || {
        daemon.while_taking_runs(|| {
            held.send(()).unwrap();
            std::thread::sleep(Duration::from_secs(1));
        });
    });
    holding.recv().unwrap();

    let calls: Vec<_> = (0..200)
        .map(|_| {
            let (agent, terminal) = (std::sync::Arc::clone(&agent), terminal.clone());
            tokio::spawn(async move {
                agent
                    .request(
                        "terminal.write",
                        json!({"id": terminal, "data": STANDARD.encode(b"k")}),
                    )
                    .await
            })
        })
        .collect();
    tokio::time::sleep(Duration::from_millis(500)).await;
    let during = threads();
    assert!(
        during <= before + 8,
        "200 waiting callers took {} threads",
        during.saturating_sub(before)
    );

    holder.join().unwrap();
    for call in calls {
        tokio::time::timeout(Duration::from_secs(10), call)
            .await
            .expect("every RPC replies once the hold ends")
            .unwrap()
            .ok();
    }
}
