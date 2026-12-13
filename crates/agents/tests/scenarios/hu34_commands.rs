use serde_json::{Value, json};

use crate::common::Fixture;

async fn listed(f: &Fixture, id: &str) -> Vec<String> {
    let read = f.call("agent.commands", json!({"id": id})).await.unwrap();
    read["commands"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["name"].as_str().unwrap().to_owned())
        .collect()
}

async fn push(f: &Fixture, id: &str, commands: Value) {
    let payload = json!({"type": "system", "subtype": "commands_changed", "commands": commands});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": f.attempt(id).await, "payload": payload}),
    )
    .await
    .unwrap();
}

fn row(name: &str) -> Value {
    json!({"name": name, "description": "d", "argumentHint": "<x>", "aliases": [], "builtin": false})
}

#[tokio::test]
async fn hu34_commands_changed_replaces_the_stored_list() {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    push(&f, &id, json!([row("deploy"), row("ship")])).await;
    assert_eq!(listed(&f, &id).await, ["deploy", "ship"]);
    push(&f, &id, json!([row("review")])).await;
    assert_eq!(listed(&f, &id).await, ["review"]);
}

#[tokio::test]
async fn hu34_agent_commands_reads_the_list() {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    assert!(
        listed(&f, &id).await.is_empty(),
        "an Agent with no list answers an empty one"
    );
    push(&f, &id, json!([row("deploy")])).await;
    let read = f.call("agent.commands", json!({"id": id})).await.unwrap();
    assert_eq!(read["commands"][0]["argumentHint"], "<x>");
}

#[test]
fn hu34_the_adapter_gains_no_fourth_seam() {
    let source = include_str!("../../src/lib.rs");
    let at = source.find("pub trait AgentAdapter").unwrap();
    let body = &source[at..source[at..].find("\n}").map(|end| at + end).unwrap()];
    assert_eq!(body.matches("fn ").count(), 1, "{body}");
}
