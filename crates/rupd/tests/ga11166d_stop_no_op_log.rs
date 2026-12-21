#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/idle.rs"]
mod idle;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use idle::idle;
use rpc::Client;
use serde_json::json;

fn no_op_lines(run: &child_run::Run, id: &str) -> Vec<String> {
    std::fs::read_to_string(run.data.path().join("rupd.log"))
        .unwrap_or_default()
        .lines()
        .filter(|line| line.contains("no-op") && line.contains(id))
        .map(str::to_owned)
        .collect()
}

async fn door(run: &child_run::Run) -> Client {
    let door = Client::connect(&run.daemon.socket).await.unwrap();
    door.request(
        "daemon.identify",
        json!({"actor":{"kind":"agent","id":"door-ga11166d","parent":null}}),
    )
    .await
    .unwrap();
    door
}

#[tokio::test]
async fn ga11166d_a_removed_agent_stop_logs_one_no_op_line() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    run.user
        .request("rail.remove", json!({"id": run.child}))
        .await
        .unwrap();
    let door = door(&run).await;
    door.request("agent.stop", json!({"id":run.child}))
        .await
        .expect("the stop succeeds");
    let lines = no_op_lines(&run, &run.child);
    assert_eq!(lines.len(), 1, "{lines:?}");
    assert!(lines[0].contains("door-ga11166d"), "{lines:?}");
}

#[tokio::test]
async fn ga11166d_a_refused_or_live_stop_logs_no_no_op_line() {
    let run = child_run::Run::start().await;
    let door = door(&run).await;
    let _ = door.request("agent.stop", json!({"id":"999999"})).await;
    let _ = door.request("agent.stop", json!({"id":run.child})).await;
    assert!(no_op_lines(&run, "").is_empty());
}
