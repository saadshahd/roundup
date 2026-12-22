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
use std::time::Duration;

fn typed(screen: &str) -> String {
    let bytes: Vec<u8> = screen
        .lines()
        .filter_map(|line| line.trim().strip_prefix("BYTE:"))
        .filter_map(|hex| u8::from_str_radix(hex.trim(), 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

async fn stop_with(run: &Run, tokens: u64) {
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{
                "hook_event_name":"Stop",
                "usage":{"input_tokens":1,"cache_read_input_tokens":tokens - 1,"cache_creation_input_tokens":0}}}),
        )
        .await
        .unwrap();
}

async fn asked(run: &Run) -> bool {
    let pad = format!("note-{}", run.child);
    tokio::time::timeout(BOUND, async {
        loop {
            if typed(&run.screen().await).contains(&pad) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .is_ok()
}

async fn not_asked(run: &Run) -> bool {
    tokio::time::sleep(Duration::from_millis(400)).await;
    !typed(&run.screen().await).contains(&format!("note-{}", run.child))
}

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

#[tokio::test]
async fn cc1_an_agent_over_the_threshold_is_asked_for_its_note_at_its_next_stop() {
    let run = Run::start().await;
    stop_with(&run, 110_000).await;
    assert!(asked(&run).await);
}

#[tokio::test]
async fn cc1_a_fresh_agent_starts_from_the_note_in_the_old_ones_place() {
    let run = Run::start().await;
    let old = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":"Sweep","ask":"sweep the data","done":"it is swept","limits":["no deploy"]}}),
        )
        .await
        .unwrap();
    let a = old["id"].as_str().unwrap().to_owned();
    run.user
        .request(
            "agent.signal",
            json!({"id":a,"attempt":old["attempt"],"payload":{"hook_event_name":"Stop",
                "usage":{"input_tokens":125000}}}),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(300)).await;
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{a}"), "text": "Next step: finish the sweep"}),
        )
        .await
        .unwrap();
    let fresh = tokio::time::timeout(BOUND, async {
        loop {
            let now = tree(&run).await;
            if !now.iter().any(|n| n["id"] == a)
                && let Some(node) = now
                    .iter()
                    .find(|n| n["id"] != a && n["work"] == old["work"] && n["id"] != run.child)
            {
                return node.clone();
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert_eq!(fresh["parent"], old["parent"]);
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": fresh["id"]}))
        .await
        .unwrap()
        .to_string();
    assert!(prompt.contains("Next step: finish the sweep"), "{prompt}");
    assert!(
        !prompt.contains(&a) || prompt.contains(&format!("note-{a}")),
        "{prompt}"
    );
}

#[tokio::test]
async fn cc1_an_agent_below_the_threshold_is_not_asked() {
    let run = Run::start().await;
    stop_with(&run, 99_000).await;
    assert!(not_asked(&run).await);
}

#[tokio::test]
async fn cc1_the_context_size_follows_the_latest_usage() {
    let run = Run::start().await;
    stop_with(&run, 40_000).await;
    assert!(not_asked(&run).await);
    stop_with(&run, 120_000).await;
    assert!(asked(&run).await);
}

#[tokio::test]
async fn cc1_no_context_count_reaches_a_result() {
    let run = Run::start().await;
    stop_with(&run, 125_000).await;
    let node = tree(&run)
        .await
        .into_iter()
        .find(|n| n["id"] == run.child)
        .unwrap()
        .to_string();
    assert!(
        !node.contains("125000") && !node.contains("124999"),
        "{node}"
    );
}

#[tokio::test]
async fn hb2_a_handoff_leaves_no_ended_note_about_the_todos_it_handed_over() {
    let run = Run::start().await;
    std::fs::write(run.dir.path().join("order-submit"), "accept").unwrap();
    let call = |method: &'static str, params: Value| {
        let user = run.user.clone();
        async move { user.request(method, params).await.unwrap() }
    };
    let door = call("rail.createWorkstream", json!({"name": "Ship"})).await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    call("rail.startDoor", json!({"id": door})).await;
    let attempt = tree(&run).await.iter().find(|n| n["id"] == door).unwrap()["attempt"].clone();
    call(
        "agent.signal",
        json!({"id": door, "attempt": attempt, "payload": {"hook_event_name": "UserPromptSubmit"}}),
    )
    .await;
    let old = call(
        "agent.spawn",
        json!({"name": "worker", "cwd": run.dir.path(), "parent": door, "engine": "claude-code"}),
    )
    .await;
    let a = old["id"].as_str().unwrap().to_owned();
    tokio::time::timeout(BOUND, async {
        let screen = json!({"id": old["terminal_id"], "after": 0});
        while !call("terminal.read", screen.clone()).await["text"]
            .as_str()
            .unwrap()
            .contains("READY")
        {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the worker takes typing before its Stop");
    let todo = call("todo.create", json!({"title": "t"})).await["id"].clone();
    call(
        "todo.assign",
        json!({"id": todo, "owner": {"kind": "agent", "id": a, "parent": door}}),
    )
    .await;
    call(
        "agent.signal",
        json!({"id": a, "attempt": old["attempt"], "payload": {"hook_event_name": "Stop",
            "usage": {"input_tokens": 125_000}}}),
    )
    .await;
    tokio::time::sleep(Duration::from_millis(300)).await;
    call(
        "pad.create",
        json!({"name": format!("note-{a}"), "text": "Next step: finish"}),
    )
    .await;
    tokio::time::timeout(BOUND, async {
        while tree(&run).await.iter().any(|n| n["id"] == a) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    for _ in 0..3 {
        call("todo.create", json!({"title": "pass"})).await;
    }
    let owner = |todos: &Value| {
        todos
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["id"] == todo)
            .unwrap()["owner"]["id"]
            .clone()
    };
    assert_ne!(owner(&call("todo.list", Value::Null).await), a);
    let notes: Vec<String> = call("message.list", json!({}))
        .await
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["to"] == door.as_str())
        .filter_map(|m| m["body"].as_str())
        .filter(|b| b.starts_with("[ended]"))
        .map(str::to_owned)
        .collect();
    assert!(
        notes.iter().all(|n| !n.contains("open Todos it owns")),
        "{notes:?}"
    );
}
