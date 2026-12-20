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

use child_run::{BOUND, Run};
use serde_json::{Value, json};

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn stopped_with_note(note: &str) -> (Run, String) {
    let run = Run::start().await;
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
    run.user
        .request("agent.stop", json!({"id": a}))
        .await
        .unwrap();
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{a}"), "text": note}),
        )
        .await
        .unwrap();
    (run, a)
}

#[tokio::test]
async fn pu2_a_pickup_starts_a_fresh_agent_with_the_work_order_and_the_note() {
    let (run, a) = stopped_with_note("Next step: run the migration").await;
    let before = tree(&run)
        .await
        .iter()
        .find(|n| n["id"] == a)
        .unwrap()
        .clone();
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    let b_id = b["id"].as_str().unwrap().to_owned();
    assert_ne!(b_id, a);
    assert_eq!(b["work"], before["work"]);
    assert_eq!(b["parent"], before["parent"]);
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b_id}))
        .await
        .unwrap()
        .to_string();
    assert!(prompt.contains("Next step: run the migration"), "{prompt}");
    assert!(prompt.contains(&format!("note-{a}")), "{prompt}");
}

#[tokio::test]
async fn pu5_the_first_prompt_carries_the_confirm_and_never_reopen_rules() {
    let (run, a) = stopped_with_note("Decisions: working use sqlite").await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b}))
        .await
        .unwrap()
        .to_string();
    assert!(
        prompt.contains("confirm every `working` decision"),
        "{prompt}"
    );
    assert!(
        prompt.contains("Never raise a `settled` decision again"),
        "{prompt}"
    );
}

#[tokio::test]
async fn pu2_the_fresh_agent_takes_the_exited_ones_place() {
    let (run, a) = stopped_with_note("Next step: x").await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    tokio::time::timeout(BOUND, async {
        while tree(&run).await.iter().any(|n| n["id"] == a) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(tree(&run).await.iter().any(|n| n["id"] == b));
}

#[tokio::test]
async fn pu2_a_long_note_is_cut_at_32_kb_and_names_the_pad() {
    let (run, a) = stopped_with_note(&"Q".repeat(40 * 1024)).await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b}))
        .await
        .unwrap()
        .to_string();
    let kept = prompt.matches('Q').count();
    assert!(kept > 0 && kept <= 32 * 1024, "{}", prompt.len());
    assert!(prompt.len() <= 8192, "{}", prompt.len());
    assert!(prompt.contains("pad_read"), "the cut names the Pad");
}

#[tokio::test]
async fn pu2_a_door_or_a_running_agent_is_refused() {
    let run = Run::start().await;
    let running = run.child.clone();
    let err = run
        .user
        .request("agent.pickUp", json!({"id": running}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::CONFLICT);
    let err = run
        .user
        .request("agent.pickUp", json!({"id": "nope"}))
        .await
        .unwrap_err();
    assert_eq!(err.code, rpc::code::NOT_FOUND);
    assert!(tree(&run).await.iter().any(|n| n["id"] == running));
}

#[tokio::test]
async fn pu2_the_pickup_argv_has_no_resume() {
    let (run, a) = stopped_with_note("Next step: x").await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let launches = run.dir.path().join(format!("launches-{b}.jsonl"));
    let line = tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&launches)
                && let Some(line) = text.lines().next()
            {
                return line.to_owned();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let argv = serde_json::from_str::<Value>(&line).unwrap()["argv"].to_string();
    assert!(!argv.contains("--resume"), "{argv}");
}

#[tokio::test]
async fn pu2_a_failed_start_keeps_the_old_agent() {
    let (run, a) = stopped_with_note("Next step: x").await;
    std::fs::remove_file(run.dir.path().join("claude")).unwrap();
    let before = tree(&run).await;
    let err = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap_err();
    assert!(!err.message.is_empty());
    assert_eq!(tree(&run).await, before);
}

#[tokio::test]
async fn hb2_a_pickup_moves_the_open_todos_of_the_ended_agent_to_the_new_one() {
    let (run, a) = stopped_with_note("Next step: x").await;
    let mut ids = Vec::new();
    for owner in [json!(a), json!("child")] {
        let todo = run
            .user
            .request("todo.create", json!({"title": "t"}))
            .await
            .unwrap();
        run.user
            .request("todo.assign", json!({"id": todo["id"], "owner": owner}))
            .await
            .unwrap();
        ids.push(todo["id"].clone());
    }
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()["id"]
        .clone();
    let todos = run.user.request("todo.list", Value::Null).await.unwrap();
    let owner = |id: &Value| {
        todos
            .as_array()
            .unwrap()
            .iter()
            .find(|t| &t["id"] == id)
            .unwrap()["owner"]["id"]
            .clone()
    };
    assert_eq!(owner(&ids[0]), b);
    assert_ne!(owner(&ids[1]), b);
}
