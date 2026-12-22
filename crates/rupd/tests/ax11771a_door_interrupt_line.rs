#![allow(
    dead_code,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/idle.rs"]
mod idle;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use door_terminals::order_child;
use idle::idle;
use rpc::Client;
use serde_json::json;

const LINE: &str = "Interrupted by a Door, not the user. This text is the go-ahead.";

async fn working(run: &child_run::Run) {
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"UserPromptSubmit","prompt":"long"}}),
        )
        .await
        .unwrap();
}

async fn stopped(run: &child_run::Run) {
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{"hook_event_name":"Stop"}}),
        )
        .await
        .unwrap();
}

async fn interrupted(run: &child_run::Run, by: &Client) {
    working(run).await;
    let error = by
        .request("agent.interrupt", json!({"id":run.child}))
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::NOT_ACKED, "{error:?}");
}

async fn send(run: &child_run::Run, body: &str) {
    run.user
        .request(
            "message.send",
            json!({"to": run.child, "kind": "note", "body": body}),
        )
        .await
        .unwrap();
}

async fn received_with(run: &child_run::Run, body: &str) -> String {
    let path = run.dir.path().join(format!("received-{}.jsonl", run.child));
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&path)
                && text.contains(body)
            {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

async fn ready(run: &child_run::Run) {
    idle(run).await;
    rupd_harness::agent_spool_drained(run.dir.path(), &run.child).await;
}

#[tokio::test]
async fn ax11771a_the_first_text_after_a_door_interrupt_names_the_door_once() {
    let (run, door) = order_child().await;
    ready(&run).await;
    interrupted(&run, &door).await;
    stopped(&run).await;
    send(&run, "carry on with the PR").await;
    let first = received_with(&run, "carry on with the PR").await;
    assert_eq!(first.matches(LINE).count(), 1, "{first}");
    assert!(
        first.find(LINE) < first.find("carry on with the PR"),
        "{first}"
    );
    stopped(&run).await;
    send(&run, "and then merge").await;
    let all = received_with(&run, "and then merge").await;
    assert_eq!(all.matches(LINE).count(), 1, "{all}");
    run.finish().await;
}

#[tokio::test]
async fn ax11771a_a_user_interrupt_adds_no_door_line() {
    let (run, _door) = order_child().await;
    ready(&run).await;
    interrupted(&run, &run.user).await;
    stopped(&run).await;
    send(&run, "carry on with the PR").await;
    let all = received_with(&run, "carry on with the PR").await;
    assert!(!all.contains(LINE), "{all}");
    run.finish().await;
}

#[tokio::test]
async fn ax11771a_a_second_door_interrupt_before_delivery_adds_the_line_once() {
    let (run, door) = order_child().await;
    ready(&run).await;
    interrupted(&run, &door).await;
    interrupted(&run, &door).await;
    stopped(&run).await;
    send(&run, "carry on with the PR").await;
    let all = received_with(&run, "carry on with the PR").await;
    assert_eq!(all.matches(LINE).count(), 1, "{all}");
    run.finish().await;
}
