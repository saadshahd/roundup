use crate::child_run;
use child_run::Run;
use serde_json::{Value, json};
use std::time::Duration;

async fn tree(run: &Run) -> Value {
    run.user.request("rail.tree", ()).await.unwrap()
}

fn ids(tree: &Value) -> Vec<String> {
    tree.as_array()
        .unwrap()
        .iter()
        .map(|node| node["id"].as_str().unwrap().to_owned())
        .collect()
}

async fn asked(run: &Run) -> bool {
    tokio::time::sleep(Duration::from_millis(400)).await;
    let typed: Vec<u8> = run
        .screen()
        .await
        .lines()
        .filter_map(|line| line.trim().strip_prefix("BYTE:"))
        .filter_map(|hex| u8::from_str_radix(hex.trim(), 16).ok())
        .collect();
    String::from_utf8_lossy(&typed).contains(&format!("note-{}", run.child))
}

#[tokio::test]
async fn cc10_a_session_over_any_size_gets_no_note_request_stop_or_successor() {
    let run = Run::start().await;
    let before = ids(&tree(&run).await);
    run.user
        .request(
            "agent.signal",
            json!({"id":run.child,"attempt":run.attempt,"payload":{
                "hook_event_name":"Stop","usage":{"input_tokens":1_000_000}}}),
        )
        .await
        .unwrap();
    assert!(!asked(&run).await, "no note is asked");
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", run.child), "text": "Next step: carry on"}),
        )
        .await
        .unwrap();
    tokio::time::sleep(Duration::from_millis(400)).await;
    let after = tree(&run).await;
    assert_eq!(ids(&after), before, "no successor");
    let node = after
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == run.child.as_str())
        .unwrap();
    assert!(!node["terminal_id"].is_null(), "no stop: {node}");
}
