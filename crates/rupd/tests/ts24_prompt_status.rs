use crate::{child_run, idle, rupd_harness};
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
async fn ts24_a_prompt_to_a_reported_idle_agent_is_written_at_once() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    signal(&run, "UserPromptSubmit").await;
    signal(&run, "Stop").await;
    let prompt = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"one more"}));
    let accept = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        signal(&run, "UserPromptSubmit").await;
    };
    let (reply, ()) = tokio::join!(prompt, accept);
    assert!(reply.unwrap()["waiting"].is_null());
    run.finish().await;
}

#[tokio::test]
async fn ts24_a_queued_prompt_names_the_status_that_holds_it() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    signal(&run, "UserPromptSubmit").await;
    let reply = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"later"}))
        .await
        .unwrap();
    assert_eq!(reply["waiting"], true, "{reply}");
    assert!(
        reply["text"].as_str().unwrap().contains("Agent is working"),
        "{reply}"
    );
    run.finish().await;
}
