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
async fn ga11166a_agent_prompt_to_a_working_agent_under_load_answers_waiting() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("hot-cpu"), "0").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    signal(&run, "UserPromptSubmit").await;
    let received = run.dir.path().join(format!("received-{}.jsonl", run.child));
    let reply = tokio::time::timeout(
        std::time::Duration::from_secs(5),
        run.user
            .request("agent.prompt", json!({"id":run.child,"text":"the answer"})),
    )
    .await
    .expect("the reply came inside the bound")
    .expect("no -32004 for an accepted text");
    assert_eq!(reply["waiting"], true, "{reply}");
    let id = reply["message"].as_u64().unwrap();
    assert!(!received.exists());
    signal(&run, "Stop").await;
    tokio::time::timeout(child_run::BOUND, async {
        while !std::fs::read_to_string(&received)
            .is_ok_and(|text| text.matches("the answer").count() == 1)
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            let all = run
                .user
                .request("message.list", json!({"to": run.child}))
                .await
                .unwrap();
            if all
                .as_array()
                .unwrap()
                .iter()
                .any(|m| m["id"].as_u64() == Some(id) && m["status"] == "delivered")
            {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    run.finish().await;
}

#[tokio::test]
async fn ga11166c_stopping_a_removed_agent_succeeds_and_changes_nothing() {
    let run = child_run::Run::start().await;
    run.user
        .request("rail.remove", json!({"id": run.child}))
        .await
        .unwrap();
    let before = run.user.request("rail.tree", json!({})).await.unwrap();
    run.user
        .request("agent.stop", json!({"id": run.child}))
        .await
        .expect("a stop of a removed Agent replies ()");
    assert_eq!(
        run.user.request("rail.tree", json!({})).await.unwrap(),
        before
    );
}

#[tokio::test]
async fn ga11166c_stopping_an_id_never_seen_is_still_not_found() {
    let run = child_run::Run::start().await;
    let refused = run
        .user
        .request("agent.stop", json!({"id": "99999"}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, rpc::code::NOT_FOUND, "{refused:?}");
    run.finish().await;
}
