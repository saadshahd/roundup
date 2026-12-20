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

async fn stopped_then_resumed(turn_start: bool) -> child_run::Run {
    let mut run = child_run::Run::start().await;
    idle(&run).await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    if turn_start {
        std::fs::write(run.dir.path().join("turn-start-on-resume"), "").unwrap();
    }
    run.resumed().await;
    if turn_start {
        run.user
            .request(
                "agent.signal",
                json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"Stop"}}),
            )
            .await
            .unwrap();
    }
    run
}

#[tokio::test]
async fn ts21_agent_prompt_after_a_resume_that_saw_a_turn_start_types_at_once() {
    let run = stopped_then_resumed(true).await;
    idle(&run).await;
    let prompt = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"typed now"}));
    let submit = async {
        while !run.screen().await.contains("BYTE:0d") {
            tokio::task::yield_now().await;
        }
        for _ in 0..4000 {
            tokio::task::yield_now().await;
            run.user
                .request(
                    "agent.signal",
                    json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"typed now"}}),
                )
                .await
                .unwrap();
        }
    };
    let reply = tokio::select! { reply = prompt => reply, () = submit => unreachable!() };
    let reply = reply.unwrap();
    assert!(reply.get("waiting").is_none_or(|w| w.is_null()), "{reply}");
    run.finish().await;
}

#[tokio::test]
async fn ts21_agent_prompt_after_a_silent_resume_still_answers_waiting() {
    let run = stopped_then_resumed(false).await;
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        run.user.request(
            "agent.prompt",
            json!({"id":run.child,"text":"after the resume"}),
        ),
    )
    .await
    .expect("inside the bound")
    .unwrap();
    assert_eq!(reply["waiting"], true, "{reply}");
    run.finish().await;
}
