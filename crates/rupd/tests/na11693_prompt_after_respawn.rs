use crate::{child_run, idle, rupd_harness};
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
        .await
        .unwrap();
    assert_eq!(reply["waiting"], true, "{reply}");
    run.finish().await;
}
