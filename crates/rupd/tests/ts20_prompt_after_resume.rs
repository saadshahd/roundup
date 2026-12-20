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
async fn ts20_agent_prompt_to_a_slow_resuming_agent_answers_waiting_and_writes_once() {
    let mut run = child_run::Run::start().await;
    idle(&run).await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    run.resumed().await;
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
    assert!(
        reply["message"].is_number() || reply["message"].is_string(),
        "{reply}"
    );
    let received = run.dir.path().join(format!("received-{}.jsonl", run.child));
    tokio::time::timeout(child_run::BOUND, async {
        while !std::fs::read_to_string(&received)
            .is_ok_and(|text| text.matches("after the resume").count() == 1)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!run.recorded_input().await.contains("after the resume"));
    run.finish().await;
}

#[tokio::test]
async fn ts20_agent_prompt_to_an_idle_agent_still_types_at_once() {
    let run = child_run::Run::start().await;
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
