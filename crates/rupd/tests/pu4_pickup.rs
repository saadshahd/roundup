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

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn exited(run: &Run, name: &str, note: Option<&str>) -> String {
    let a = run
        .user
        .request(
            "agent.spawn",
            json!({"name":name,"cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":name,"ask":"work","done":"done","limits":[]}}),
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
    if let Some(note) = note {
        run.user
            .request(
                "pad.create",
                json!({"name": format!("note-{a}"), "text": note}),
            )
            .await
            .unwrap();
    }
    a
}

async fn prompt_of(run: &Run, id: &str) -> String {
    run.user
        .request("agent.spawnPrompt", json!({"id": id}))
        .await
        .unwrap()
        .to_string()
}

#[tokio::test]
async fn pu4_one_call_starts_a_fresh_agent_for_every_note() {
    let run = Run::start().await;
    let a = exited(&run, "one", Some("Next step: one")).await;
    let b = exited(&run, "two", Some("Next step: two")).await;
    let bare = exited(&run, "bare", None).await;
    let out = run
        .user
        .request("agent.pickUp", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(out["failed"].as_array().unwrap().len(), 0, "{out}");
    let started = out["started"].as_array().unwrap();
    assert_eq!(started.len(), 2, "{out}");
    let ids: Vec<&str> = started.iter().map(|n| n["id"].as_str().unwrap()).collect();
    let rail = tree(&run).await;
    assert!(!rail.iter().any(|n| n["id"] == a || n["id"] == b));
    assert!(rail.iter().any(|n| n["id"] == bare));
    for id in ids {
        let p = prompt_of(&run, id).await;
        assert!(
            p.contains("Next step: one") || p.contains("Next step: two"),
            "{p}"
        );
    }
}

#[tokio::test]
async fn pu4_one_failed_start_does_not_stop_the_others() {
    let run = Run::start().await;
    let a = exited(&run, "one", Some("x")).await;
    let b = exited(&run, "two", Some("y")).await;
    std::fs::remove_file(run.dir.path().join("claude")).unwrap();
    let out = run
        .user
        .request("agent.pickUp", json!({"scope": "project"}))
        .await
        .unwrap();
    let failed: Vec<&str> = out["failed"]
        .as_array()
        .unwrap()
        .iter()
        .map(|f| f["id"].as_str().unwrap())
        .collect();
    assert!(
        failed.contains(&a.as_str()) && failed.contains(&b.as_str()),
        "{out}"
    );
    assert!(
        out["failed"][0]["error"]
            .as_str()
            .is_some_and(|e| !e.is_empty())
    );
}

#[tokio::test]
async fn pu4_a_second_call_starts_nothing_for_a_picked_up_agent() {
    let run = Run::start().await;
    exited(&run, "one", Some("x")).await;
    let first = run
        .user
        .request("agent.pickUp", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(first["started"].as_array().unwrap().len(), 1);
    let second = run
        .user
        .request("agent.pickUp", json!({"scope": "project"}))
        .await
        .unwrap();
    assert_eq!(second["started"].as_array().unwrap().len(), 0, "{second}");
    assert_eq!(second["failed"].as_array().unwrap().len(), 0, "{second}");
}

#[tokio::test]
async fn pu4_the_first_prompt_asks_for_a_three_to_five_line_briefing() {
    let run = Run::start().await;
    let a = exited(&run, "one", Some("x")).await;
    let out = run
        .user
        .request("agent.pickUp", json!({"scope": "project"}))
        .await
        .unwrap();
    let b = out["started"][0]["id"].as_str().unwrap();
    let p = prompt_of(&run, b).await;
    assert!(p.contains("briefing of 3 to 5 lines"), "{p}");
    let single = exited(&run, "solo", Some("y")).await;
    let one = run
        .user
        .request("agent.pickUp", json!({"id": single}))
        .await
        .unwrap();
    assert!(
        !prompt_of(&run, one["id"].as_str().unwrap())
            .await
            .contains("briefing of 3 to 5")
    );
    let _ = a;
}
