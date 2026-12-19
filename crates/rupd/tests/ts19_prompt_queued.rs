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

async fn signal(run: &child_run::Run, event: &str) {
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":event,"prompt":"busy"}}),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn ts19_agent_prompt_to_a_working_agent_is_queued_and_written_when_idle() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    signal(&run, "UserPromptSubmit").await;
    let received = run.dir.path().join(format!("received-{}.jsonl", run.child));
    let reply = run
        .user
        .request(
            "agent.prompt",
            json!({"id":run.child,"text":"the user's answer"}),
        )
        .await
        .unwrap();
    assert_eq!(reply["waiting"], true, "{reply}");
    assert!(!received.exists());
    assert!(!run.recorded_input().await.contains("the user's answer"));
    signal(&run, "Stop").await;
    tokio::time::timeout(child_run::BOUND, async {
        while !std::fs::read_to_string(&received)
            .is_ok_and(|text| text.matches("the user's answer").count() == 1)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    run.finish().await;
}

#[tokio::test]
async fn ts19_agent_prompt_to_an_ended_agent_names_message_send() {
    let run = child_run::Run::start().await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    let err = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"too late"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::NOT_FOUND, "{err:?}");
    assert!(err.message.contains("message_send"), "{err:?}");
}
