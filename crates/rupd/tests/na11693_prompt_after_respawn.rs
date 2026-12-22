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

async fn ended_and_respawned(run: &mut child_run::Run) {
    idle(run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    run.resumed().await;
}

#[tokio::test]
async fn na11693a_a_prompt_to_a_respawned_idle_agent_answers_waiting() {
    let mut run = child_run::Run::start().await;
    ended_and_respawned(&mut run).await;
    idle(&run).await;
    let reply = run
        .user
        .request(
            "agent.prompt",
            json!({"id":run.child,"text":"after the respawn"}),
        )
        .await
        .unwrap();
    assert_eq!(reply["waiting"], true, "{reply}");
    let received = run.dir.path().join(format!("received-{}.jsonl", run.child));
    tokio::time::timeout(child_run::BOUND, async {
        while !std::fs::read_to_string(&received)
            .is_ok_and(|text| text.matches("after the respawn").count() == 1)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!run.recorded_input().await.contains("after the respawn"));
    run.finish().await;
}

#[tokio::test]
async fn na11693a_a_prompt_to_a_respawned_starting_agent_is_queued() {
    let mut run = child_run::Run::start().await;
    ended_and_respawned(&mut run).await;
    let reply = run
        .user
        .request(
            "agent.prompt",
            json!({"id":run.child,"text":"while starting"}),
        )
        .await;
    match reply {
        Ok(reply) => assert!(
            reply["waiting"] == true || reply.get("waiting").is_none_or(|w| w.is_null()),
            "{reply}"
        ),
        Err(error) => panic!("{error:?}"),
    }
    run.finish().await;
}

#[tokio::test]
async fn na11693b_a_refused_prompt_carries_the_last_terminal_lines() {
    // The fake `claude` sends no `UserPromptSubmit` without `order-submit`: it never accepts.
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("steer-bound-ms"), "300").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    let refused = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"never taken"}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, rpc::code::NOT_ACCEPTED, "{refused:?}");
    let (_, lines) = refused
        .message
        .split_once("last Terminal lines:\n")
        .unwrap_or_else(|| panic!("{refused:?}"));
    assert!(lines.contains("BYTE:0d"), "{refused:?}");
    run.finish().await;
}
