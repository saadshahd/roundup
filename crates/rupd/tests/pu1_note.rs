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

fn typed(screen: &str) -> String {
    let bytes: Vec<u8> = screen
        .lines()
        .filter_map(|line| line.trim().strip_prefix("BYTE:"))
        .filter_map(|hex| u8::from_str_radix(hex.trim(), 16).ok())
        .collect();
    String::from_utf8_lossy(&bytes).into_owned()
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

async fn notes(run: &Run) -> Vec<Value> {
    run.user
        .request("pad.list", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|pad| pad["name"].as_str().is_some_and(|n| n.starts_with("note-")))
        .cloned()
        .collect()
}

#[tokio::test]
async fn pu1_the_ask_names_the_pad_and_the_four_sections() {
    let run = Run::start().await;
    run.user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    asked(&run).await;
    let ask = agents::note_ask(&run.child);
    let at = |word: &str| ask.find(word).unwrap_or_else(|| panic!("{word}: {ask}"));
    assert!(ask.contains(&format!("`note-{}`", run.child)));
    assert!(at("Stopped at") < at("Next step"));
    assert!(at("Next step") < at("Open questions"));
    assert!(at("Open questions") < at("Decisions"));
}

#[tokio::test]
async fn pu1_the_note_is_one_pad_in_the_agents_workstream() {
    let run = Run::start().await;
    let name = format!("note-{}", run.child);
    run.user
        .request("pad.create", json!({"name": name, "text": "Next step: go"}))
        .await
        .unwrap();
    let found = notes(&run).await;
    assert_eq!(found.len(), 1, "{found:?}");
    assert_eq!(found[0]["name"], json!(name));
    assert_eq!(
        found[0]["home"],
        Value::Null,
        "the Project root, as the Agent is in no Workstream"
    );
}

#[tokio::test]
async fn pu1_a_second_ask_rewrites_the_same_pad() {
    let run = Run::start().await;
    let name = format!("note-{}", run.child);
    run.user
        .request("pad.create", json!({"name": name, "text": "one"}))
        .await
        .unwrap();
    run.user
        .request("agent.callItADay", json!({"scope": "project"}))
        .await
        .unwrap();
    asked(&run).await;
    run.user
        .request("pad.write", json!({"name": name, "text": "two"}))
        .await
        .unwrap();
    let found = notes(&run).await;
    assert_eq!(found.len(), 1, "{found:?}");
    let pad = run
        .user
        .request("pad.read", json!({"name": name}))
        .await
        .unwrap();
    assert_eq!(pad["text"], json!("two"));
}
