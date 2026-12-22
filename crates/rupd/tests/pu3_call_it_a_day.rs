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
use serde_json::json;

fn typed(screen: &str) -> String {
    let bytes: Vec<u8> = screen
        .lines()
        .filter_map(|line| line.trim().strip_prefix("BYTE:"))
        .filter_map(|hex| u8::from_str_radix(hex.trim(), 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
}

fn accepts(project: &std::path::Path) {
    std::fs::write(project.join("order-submit"), "").unwrap();
}

async fn asked(run: &Run) -> String {
    let pad = format!("note-{}", run.child);
    tokio::time::timeout(BOUND, async {
        loop {
            let seen = typed(&run.screen().await);
            if seen.contains(&pad) {
                return seen;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap()
}

#[tokio::test]
async fn pu3_every_live_agent_in_the_scope_is_asked_and_then_stopped() {
    let run = Run::start_with(accepts).await;
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([run.child]), "{out}");
    asked(&run).await;
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", run.child), "text": "Next step: go"}),
        )
        .await
        .unwrap();
    tokio::time::timeout(BOUND, async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            let node = tree
                .as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == json!(run.child))
                .unwrap()
                .clone();
            if node["status"]["kind"] == "done" {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Agent is stopped once its note is written");
}

#[tokio::test]
async fn pu3_a_scope_with_no_live_agent_does_nothing() {
    let run = Run::start().await;
    run.user
        .request("agent.stop", json!({"id": run.child}))
        .await
        .unwrap();
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([]), "{out}");
}

async fn signal(run: &Run, id: &str, event: &str) {
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let attempt = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(id))
        .unwrap()["attempt"]
        .clone();
    run.user
        .request(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": {"hook_event_name": event}}),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn pu3_a_working_agent_is_asked_at_its_next_stop() {
    let run = Run::start().await;
    rupd_harness::spool_drained(run.dir.path()).await;
    signal(&run, &run.child, "UserPromptSubmit").await;
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([run.child]), "{out}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let pad = format!("note-{}", run.child);
    assert!(
        !typed(&run.screen().await).contains(&pad),
        "a working Agent is not asked mid-turn"
    );
    signal(&run, &run.child, "Stop").await;
    asked(&run).await;
}

#[tokio::test]
async fn pu3_a_door_is_neither_asked_nor_stopped() {
    let run = Run::start_with(accepts).await;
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
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([run.child]), "{out}");
    asked(&run).await;
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", run.child), "text": "Next step: go"}),
        )
        .await
        .unwrap();
    let node = |tree: &serde_json::Value, id: &str| {
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == json!(id))
            .unwrap()
            .clone()
    };
    tokio::time::timeout(BOUND, async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            if node(&tree, &run.child)["status"]["kind"] == "done" {
                return tree;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    assert_ne!(
        node(&tree, &door)["status"]["kind"],
        "done",
        "the Door runs on"
    );
}

#[test]
fn pu5_the_ask_names_the_two_marks() {
    let ask = agents::note_ask("7");
    let at = |word: &str| {
        ask.find(word)
            .unwrap_or_else(|| panic!("{word} is missing: {ask}"))
    };
    assert!(at("Stopped at") < at("Next step"));
    assert!(at("Next step") < at("Open questions"));
    assert!(at("Open questions") < at("Decisions"));
    assert!(ask.contains("`note-7`") || ask.contains("Pad `note-7`"));
    for word in ["`settled`", "`working`", "owner's own words"] {
        assert!(ask.contains(word), "{word} is missing: {ask}");
    }
}

#[tokio::test]
async fn sac2_call_it_a_day_skips_a_needs_you_agent() {
    let run = Run::start().await;
    rupd_harness::spool_drained(run.dir.path()).await;
    signal(&run, &run.child, "PermissionRequest").await;
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([]), "{out}");
}

async fn signal_with(run: &Run, id: &str, payload: serde_json::Value) {
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let attempt = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(id))
        .unwrap()["attempt"]
        .clone();
    run.user
        .request(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await
        .unwrap();
}

#[tokio::test]
async fn sw11629b_an_idle_agent_with_a_running_background_task_is_not_asked_for_its_note() {
    let run = Run::start().await;
    rupd_harness::spool_drained(run.dir.path()).await;
    signal(&run, &run.child, "UserPromptSubmit").await;
    signal_with(
        &run,
        &run.child,
        json!({"hook_event_name": "SubagentStart", "agent_id": "bg1"}),
    )
    .await;
    signal(&run, &run.child, "Stop").await;
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let kind = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(run.child))
        .unwrap()["status"]["kind"]
        .clone();
    assert_eq!(kind, "working", "a Stop with a task running is not rest");
    let out = run
        .user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["asked"], json!([run.child]), "{out}");
    tokio::time::sleep(std::time::Duration::from_millis(300)).await;
    let pad = format!("note-{}", run.child);
    assert!(
        !typed(&run.screen().await).contains(&pad),
        "no prompt is written while the task runs"
    );
    signal_with(
        &run,
        &run.child,
        json!({"hook_event_name": "SubagentStop", "agent_id": "bg1"}),
    )
    .await;
    asked(&run).await;
}
