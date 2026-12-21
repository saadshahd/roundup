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
async fn ga11485a_a_spooled_signal_for_an_ended_run_drains_as_applied() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    let payload = json!({"hook_event_name":"SessionEnd","reason":"other"});

    let reply = run
        .user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":payload}),
        )
        .await
        .unwrap();
    assert!(reply.is_null(), "{reply}");

    let id = format!("{}:9999", run.child);
    let line = json!({
        "id": id,
        "method": "agent.signal",
        "params": {"id":run.child,"attempt":run.attempt,"payload":payload,"report":id},
    });
    let queue = rpc::spool::queue(
        &run.dir.path().join("rupq"),
        &run.dir.path().join("rupd.sock"),
    );
    rpc::spool::append(&queue, &id, &line.to_string()).unwrap();
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;

    let log = std::fs::read_to_string(run.data.path().join("rupd.log")).unwrap_or_default();
    assert!(!log.contains("dropped"), "{log}");
}
