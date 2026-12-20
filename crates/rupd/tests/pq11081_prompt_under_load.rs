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
use serde_json::{Value, json};

async fn messages(run: &child_run::Run) -> Vec<Value> {
    run.user
        .request("message.list", json!({"to": run.child}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"] == "the answer")
        .cloned()
        .collect()
}

#[tokio::test]
async fn pq11081a_agent_prompt_under_load_answers_waiting_and_writes_once() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("hot-cpu"), "650").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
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
        while messages(&run).await[0]["status"] != "delivered" {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(messages(&run).await[0]["id"].as_u64().unwrap(), id);
    assert!(!run.recorded_input().await.contains("the answer"));
    run.finish().await;
}

#[tokio::test]
async fn pq11081a_agent_prompt_to_an_idle_agent_on_a_calm_daemon_still_types_at_once() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("hot-cpu"), "0").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    let prompt = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"the answer"}));
    let accept = async {
        tokio::time::sleep(std::time::Duration::from_millis(500)).await;
        run.user
            .request(
                "agent.signal",
                json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"the answer"}}),
            )
            .await
            .unwrap();
    };
    let (reply, ()) = tokio::join!(prompt, accept);
    assert!(reply.unwrap()["waiting"].is_null());
    assert!(messages(&run).await.is_empty());
    run.finish().await;
}

#[tokio::test]
async fn pq11081b_a_repeated_prompt_while_pending_returns_the_first_message() {
    let run = child_run::Run::start().await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"busy"}}),
        )
        .await
        .unwrap();
    let ask = || {
        run.user
            .request("agent.prompt", json!({"id":run.child,"text":"the answer"}))
    };
    let first = ask().await.unwrap();
    let second = ask().await.unwrap();
    assert_eq!(first["waiting"], true, "{first}");
    assert_eq!(second["message"], first["message"], "{second}");
    assert_eq!(messages(&run).await.len(), 1);
    run.finish().await;
}

#[tokio::test]
async fn pq11130a_a_hot_daemon_refuses_a_prompt_to_an_ended_agent_without_a_message() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("hot-cpu"), "650").unwrap();
    })
    .await;
    idle(&run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
    run.user
        .request("agent.stop", json!({"id":run.child}))
        .await
        .unwrap();
    let refused = run
        .user
        .request("agent.prompt", json!({"id":run.child,"text":"the answer"}))
        .await
        .expect_err("an ended Agent refuses the prompt");
    let text = format!("{refused:?}");
    assert!(
        text.contains("is not running; leave it a Message with message_send"),
        "{text}"
    );
    assert!(!text.contains("waiting"), "{text}");
    assert!(messages(&run).await.is_empty());
}

#[tokio::test]
async fn pq11130b_a_restarted_daemon_clears_the_hot_reading_at_start() {
    let run = child_run::Run::start_with(|project| {
        std::fs::write(project.join("hot-cpu"), "650").unwrap();
    })
    .await;
    let reading = run.daemon.socket.with_file_name("hot-cpu");
    assert!(!reading.exists(), "the stale reading survived start");
    run.finish().await;
}
