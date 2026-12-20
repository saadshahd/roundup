#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use serde_json::{Value, json};

async fn owning(run: &Run) -> (String, Value, Value) {
    let a = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let owner = json!({"kind":"agent","id":a});
    let open = run
        .user
        .request("todo.create", json!({"title":"open one","owner":owner}))
        .await
        .unwrap();
    let done = run
        .user
        .request("todo.create", json!({"title":"done one","owner":owner}))
        .await
        .unwrap();
    run.user
        .request("todo.complete", json!({"id":done["id"]}))
        .await
        .unwrap();
    run.user
        .request("agent.stop", json!({"id": a}))
        .await
        .unwrap();
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{a}"), "text": "Next step: go"}),
        )
        .await
        .unwrap();
    (a, open, done)
}

async fn todo(run: &Run, todo: &Value) -> Value {
    run.user
        .request("todo.get", json!({"id":todo["id"]}))
        .await
        .unwrap()
}

#[tokio::test]
async fn ax11230b_a_continuation_owns_the_open_todos_of_its_predecessor() {
    let run = Run::start().await;
    let (a, open, _) = owning(&run).await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    let read = todo(&run, &open).await;
    assert_eq!(read["owner"]["id"], b["id"]);
    let history = run
        .user
        .request(
            "provenance.history",
            json!({"item": format!("todo:{}", open["id"])}),
        )
        .await
        .unwrap();
    let by_daemon = history
        .as_array()
        .unwrap()
        .iter()
        .filter(|touch| touch["actor"]["id"] == "rupd" && touch["verb"] == "wrote")
        .count();
    assert_eq!(by_daemon, 1, "{history}");
}

#[tokio::test]
async fn ax11230b_done_todos_keep_their_owner() {
    let run = Run::start().await;
    let (a, _, done) = owning(&run).await;
    run.user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    assert_eq!(todo(&run, &done).await["owner"]["id"], a);
}

#[tokio::test]
async fn ax11230b_an_ended_agent_without_a_continuation_still_reports_open_todos() {
    let run = Run::start().await;
    let (a, open, _) = owning(&run).await;
    assert_eq!(todo(&run, &open).await["owner"]["id"], a);
}
