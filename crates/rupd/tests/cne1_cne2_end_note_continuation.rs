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

async fn ended(run: &Run, continued: bool) -> (String, Option<String>, Value) {
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name": "Ship"}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.user
        .request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    let spawn = |name: &'static str| {
        let user = run.user.clone();
        let (door, dir) = (door.clone(), run.dir.path().to_owned());
        async move {
            user.request(
                "agent.spawn",
                json!({"name":name,"cwd":dir,"parent":door,
                    "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
            )
            .await
            .unwrap()["id"]
                .as_str()
                .unwrap()
                .to_owned()
        }
    };
    let a = spawn("worker").await;
    let b = if continued {
        Some(spawn("Continues worker").await)
    } else {
        None
    };
    let owner = json!({"kind":"agent","id":b.as_ref().unwrap_or(&a),"parent":door});
    let open = run
        .user
        .request("todo.create", json!({"title":"open one","owner":owner}))
        .await
        .unwrap();
    run.user
        .request("agent.stop", json!({"id": a}))
        .await
        .unwrap();
    (a, b, open)
}

/// The daemon publishes an end note once the stopped Agent stops continuing, a retry after the
/// stop call returns, so wait for the first note instead of reading once.
async fn notes(run: &Run, prefix: &str) -> Vec<String> {
    tokio::time::timeout(std::time::Duration::from_secs(20), async {
        loop {
            let found = listed(run, prefix).await;
            if !found.is_empty() {
                return found;
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("no {prefix} note"))
}

async fn listed(run: &Run, prefix: &str) -> Vec<String> {
    run.user
        .request("message.list", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|m| m["body"].as_str())
        .filter(|body| body.starts_with(prefix))
        .map(str::to_owned)
        .collect()
}

#[tokio::test]
async fn cne1_the_ended_note_names_the_continuation() {
    let run = Run::start().await;
    let (_, b, _) = ended(&run, true).await;
    let named = format!("continued by Continues worker ({})", b.unwrap());
    let ended = notes(&run, "[ended]").await;
    assert!(ended.iter().any(|body| body.contains(&named)), "{ended:?}");
}

#[tokio::test]
async fn cne1_without_a_continuation_the_end_notes_are_unchanged() {
    let run = Run::start().await;
    ended(&run, false).await;
    let ended = notes(&run, "[ended]").await;
    assert!(!ended.is_empty(), "{ended:?}");
    assert!(
        ended.iter().all(|body| !body.contains("continued by")),
        "{ended:?}"
    );
}

#[tokio::test]
async fn cne2_the_end_note_naming_a_continuation_leaves_no_open_todo_with_the_ended_child() {
    let run = Run::start().await;
    let (_, b, open) = ended(&run, true).await;
    let ended = notes(&run, "[ended]").await;
    assert!(
        ended
            .iter()
            .all(|body| !body.contains("open Todos it owns")),
        "{ended:?}"
    );
    assert!(
        ended
            .iter()
            .any(|body| body.contains("continued by") && body.contains("No open Todos remain")),
        "{ended:?}"
    );
    let read = run
        .user
        .request("todo.get", json!({"id":open["id"]}))
        .await
        .unwrap();
    assert_eq!(read["owner"]["id"], b.unwrap().as_str());
}
