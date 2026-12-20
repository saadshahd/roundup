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
async fn ax11208d_agent_prompt_to_a_long_turn_answers_waiting_inside_the_bound() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"long"}}),
        )
        .await
        .unwrap();
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        run.user
            .request("agent.prompt", json!({"id":run.child,"text":"stop now"})),
    )
    .await
    .expect("the reply came inside the bound")
    .expect("no -32004 for a working child");
    assert_eq!(reply["waiting"], true, "{reply}");
    let text = reply["text"].as_str().unwrap();
    assert!(
        text.contains("working") && text.contains("queued"),
        "{reply}"
    );
    let held = run
        .user
        .request("message.list", json!({"to": run.child}))
        .await
        .unwrap();
    assert_eq!(held[0]["id"], reply["message"], "{held}");
    assert_eq!(held[0]["status"], "pending", "{held}");
    assert!(!run.recorded_input().await.contains("stop now"));
    run.finish().await;
}
