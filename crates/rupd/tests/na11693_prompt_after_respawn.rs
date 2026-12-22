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
async fn na11693a_a_prompt_to_a_respawned_idle_agent_is_accepted() {
    let mut run = child_run::Run::start().await;
    ended_and_respawned(&mut run).await;
    idle(&run).await;
    let prompt = run.user.request(
        "agent.prompt",
        json!({"id":run.child,"text":"after the respawn"}),
    );
    let submit = async {
        while !run.screen().await.contains("BYTE:0d") {
            tokio::task::yield_now().await;
        }
        for _ in 0..4000 {
            tokio::task::yield_now().await;
            run.user
                .request(
                    "agent.signal",
                    json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"after the respawn"}}),
                )
                .await
                .unwrap();
        }
    };
    let reply = tokio::select! { reply = prompt => reply, () = submit => unreachable!() };
    let reply = reply.unwrap();
    assert!(reply.get("waiting").is_none_or(|w| w.is_null()), "{reply}");
    let screen = run.recorded_input().await;
    assert_eq!(screen.matches("BYTE:0d").count(), 1, "{screen}");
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
