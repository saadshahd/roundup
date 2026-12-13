#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use serde_json::{Value, json};

#[tokio::test]
async fn tr8929d_the_running_count_follows_the_agent_flag() {
    let run = Run::start().await;
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let child = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"job","parent":door["id"],"cwd":run.dir.path()}),
        )
        .await
        .unwrap();
    let signal = |event: Value| {
        let user = run.user.clone();
        let (id, attempt) = (child["id"].clone(), child["attempt"].clone());
        async move {
            user.request(
                "agent.signal",
                json!({"id":id,"attempt":attempt,"payload":event}),
            )
            .await
            .unwrap();
        }
    };
    let running = || async {
        let state = run
            .user
            .request("workstream.queue", Value::Null)
            .await
            .unwrap();
        state["running"].as_u64().unwrap()
    };
    let id = child["id"].as_str().unwrap().to_owned();
    let until = |want: u64| {
        let id = id.clone();
        let (running, dir) = (&running, run.dir.path());
        async move {
            rupd_harness::agent_spool_drained(dir, &id).await;
            assert_eq!(running().await, want);
        }
    };

    signal(json!({"hook_event_name":"UserPromptSubmit","prompt":"go"})).await;
    until(1).await;
    signal(json!({"hook_event_name":"Stop"})).await;
    until(0).await;
}
