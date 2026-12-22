//! IH11660b: an item in hand at two Daemon deaths is set aside and noted on its Agent's row.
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
use serde_json::json;

#[tokio::test]
async fn ih11660b_an_item_in_hand_at_two_deaths_is_set_aside_and_noted() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    let id = format!("{}:9999", run.child);
    let bytes = json!({
        "id": id,
        "method": "agent.signal",
        "params": {"id": run.child, "attempt": run.attempt,
            "payload": {"hook_event_name": "PermissionRequest", "tool_name": "Bash"}, "report": id},
    })
    .to_string();
    let queue = rpc::spool::queue(
        &run.dir.path().join("rupq"),
        &run.dir.path().join("rupd.sock"),
    );
    assert_eq!(
        rpc::spool::hold(&queue, &id).unwrap(),
        rpc::spool::Hand::Marked
    );
    assert_eq!(
        rpc::spool::hold(&queue, &id).unwrap(),
        rpc::spool::Hand::Marked
    );
    rpc::spool::append(&queue, &id, &bytes).unwrap();
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;

    let aside = queue.join(rpc::spool::SET_ASIDE).join(&id);
    assert_eq!(std::fs::read_to_string(&aside).unwrap(), bytes);
    let status = tokio::time::timeout(child_run::BOUND, async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            let node = tree
                .as_array()
                .unwrap()
                .iter()
                .find(|node| node["id"] == run.child)
                .unwrap()
                .clone();
            if node["status"]["kind"] == "needs-you" {
                break node["status"].clone();
            }
            tokio::time::sleep(std::time::Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    let label = status["label"].as_str().unwrap();
    assert!(
        label.contains(&id) && label.contains("may be waiting"),
        "{label}"
    );
    assert!(label.contains("by hand"), "{label}");

    let log = std::fs::read_to_string(run.data.path().join("rupd.log")).unwrap_or_default();
    let lines: Vec<_> = log
        .lines()
        .filter(|line| line.contains("set aside"))
        .collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(
        lines[0].contains(&id) && lines[0].contains(&run.child),
        "{log}"
    );
}
