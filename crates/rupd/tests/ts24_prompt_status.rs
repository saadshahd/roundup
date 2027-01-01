use crate::{child_run, idle, rupd_harness};
use idle::idle;
use serde_json::json;

fn written(screen: &str, text: &str) -> usize {
    let bytes: Vec<u8> = screen
        .split("BYTE:")
        .skip(1)
        .filter_map(|chunk| u8::from_str_radix(chunk.get(..2)?, 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).matches(text).count()
}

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
    let reply = reply.unwrap();
    assert!(reply["waiting"].is_null(), "{reply}");
    assert_eq!(written(&run.recorded_input().await, "one more"), 1);
    run.finish().await;
}

#[tokio::test]
async fn ts24_a_queued_prompt_names_the_status_that_holds_it() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    signal(&run, "UserPromptSubmit").await;
    let working = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"later"}))
        .await
        .unwrap();
    assert_eq!(working["waiting"], true, "{working}");
    assert!(
        working["text"]
            .as_str()
            .unwrap()
            .contains("Agent is working"),
        "{working}"
    );
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"PermissionRequest","tool_name":"Bash","tool_input":{"command":"ls"}}}),
        )
        .await
        .unwrap();
    let asking = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"and later"}))
        .await
        .unwrap();
    assert_eq!(asking["waiting"], true, "{asking}");
    assert!(
        asking["text"]
            .as_str()
            .unwrap()
            .contains("Agent is needs-you"),
        "{asking}"
    );
    run.finish().await;
}
