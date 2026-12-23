use contracts::agent::{CardAsk, RailNode, Role};
use serde_json::json;

use crate::common::Fixture;

fn asks_of(tree: &[RailNode], id: &str) -> Option<Vec<CardAsk>> {
    let node = tree.iter().find(|node| node.id == id).unwrap();
    match &node.role {
        Role::Agent(agent) => agent.card_asks.clone(),
        _ => panic!("{id} is no Agent"),
    }
}

fn card(json: &str) -> String {
    format!("Done.\n\n```card\n{json}\n```\n")
}

async fn started(f: &Fixture) -> (String, String) {
    let id = f.spawn(None, None).await.unwrap().base.id;
    let attempt = f.attempt(&id).await;
    (id, attempt)
}

async fn stop(f: &Fixture, id: &str, attempt: &str, turn: &str, text: &str) {
    let signal = |payload: serde_json::Value| {
        f.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
    };
    let session = "5d1ae2a4-0000-4000-8000-000000000001";
    signal(
        json!({"hook_event_name": "UserPromptSubmit", "session_id": session,
        "prompt_id": turn, "prompt": "go"}),
    )
    .await
    .unwrap();
    signal(json!({"hook_event_name": "Stop", "session_id": session,
        "prompt_id": turn, "last_assistant_message": text}))
    .await
    .unwrap();
}

fn ask(said: &str, at: Option<&str>, proof: Option<&str>) -> CardAsk {
    CardAsk {
        ask: said.into(),
        where_: at.map(Into::into),
        proof: proof.map(Into::into),
        state: if proof.is_some_and(|p| !p.is_empty()) {
            contracts::agent::CardAskState::Done
        } else {
            contracts::agent::CardAskState::Open
        },
    }
}

#[tokio::test]
async fn a8666a_the_last_card_with_asks_replaces_the_list() {
    let f = Fixture::running("sleep 30");
    let (id, attempt) = started(&f).await;
    let first = card(r##"{"asks":[{"ask":"land it","where":"#12","proof":null}]}"##);
    let second = format!(
        "{}{}",
        card(r##"{"asks":[{"ask":"old","where":"x"}]}"##),
        card(r##"{"facts":["a"]}"##)
            + &card(
                r##"{"asks":[{"ask":"land it","where":"#12","proof":"merged"},{"ask":"look at the Rail","where":"","proof":""}]}"##
            )
    );
    stop(&f, &id, &attempt, "t1", &first).await;
    let tree = f.until(|t| asks_of(t, &id).is_some()).await;
    assert_eq!(
        asks_of(&tree, &id).unwrap(),
        vec![ask("land it", Some("#12"), None)]
    );
    stop(&f, &id, &attempt, "t2", &second).await;
    let tree = f
        .until(|t| asks_of(t, &id).is_some_and(|asks| asks.len() == 2))
        .await;
    assert_eq!(
        asks_of(&tree, &id).unwrap(),
        vec![
            ask("land it", Some("#12"), Some("merged")),
            ask("look at the Rail", Some(""), Some(""))
        ]
    );
}

#[tokio::test]
async fn a8666a_a_card_without_asks_and_plain_text_change_nothing() {
    let f = Fixture::running("sleep 30");
    let (id, attempt) = started(&f).await;
    stop(
        &f,
        &id,
        &attempt,
        "t1",
        &card(r#"{"asks":[{"ask":"keep me"}]}"#),
    )
    .await;
    f.until(|t| asks_of(t, &id).is_some()).await;
    stop(&f, &id, &attempt, "t2", &card(r#"{"facts":["a"]}"#)).await;
    stop(&f, &id, &attempt, "t3", "just words").await;
    let tree = f.tree().await;
    assert_eq!(
        asks_of(&tree, &id).unwrap(),
        vec![ask("keep me", None, None)]
    );
}

#[tokio::test]
async fn a8666a_a_broken_card_changes_nothing() {
    let f = Fixture::running("sleep 30");
    let (id, attempt) = started(&f).await;
    stop(
        &f,
        &id,
        &attempt,
        "t1",
        &card(r#"{"asks":[{"ask":"keep me"}]}"#),
    )
    .await;
    f.until(|t| asks_of(t, &id).is_some()).await;
    stop(&f, &id, &attempt, "t2", &card(r#"{"asks":[{"ask":"#)).await;
    stop(&f, &id, &attempt, "t3", &card(r#"{"asks":"not a list"}"#)).await;
    let tree = f.tree().await;
    assert_eq!(
        asks_of(&tree, &id).unwrap(),
        vec![ask("keep me", None, None)]
    );
}

#[tokio::test]
async fn a8666a_an_empty_asks_list_clears_the_row() {
    let f = Fixture::running("sleep 30");
    let (id, attempt) = started(&f).await;
    stop(
        &f,
        &id,
        &attempt,
        "t1",
        &card(r#"{"asks":[{"ask":"one"},{"where":"no words"}]}"#),
    )
    .await;
    let tree = f.until(|t| asks_of(t, &id).is_some()).await;
    assert_eq!(asks_of(&tree, &id).unwrap(), vec![ask("one", None, None)]);
    stop(&f, &id, &attempt, "t2", &card(r#"{"asks":[]}"#)).await;
    let tree = f
        .until(|t| asks_of(t, &id).is_some_and(|asks| asks.is_empty()))
        .await;
    assert_eq!(asks_of(&tree, &id).unwrap(), vec![]);
}

#[tokio::test]
async fn a8666a_the_list_survives_clear_resume_and_reopen() {
    let f = Fixture::running("sleep 30");
    let (id, attempt) = started(&f).await;
    stop(
        &f,
        &id,
        &attempt,
        "t1",
        &card(r#"{"asks":[{"ask":"keep me"}]}"#),
    )
    .await;
    f.until(|t| asks_of(t, &id).is_some()).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": {
            "hook_event_name": "SessionStart", "source": "clear",
            "session_id": "5d1ae2a4-0000-4000-8000-000000000002"}}),
    )
    .await
    .unwrap();
    let f = f.reopen();
    let tree = f.tree().await;
    assert_eq!(
        asks_of(&tree, &id).unwrap(),
        vec![ask("keep me", None, None)]
    );
}

#[tokio::test]
async fn a8666a_an_agent_without_a_card_has_no_field() {
    let f = Fixture::running("sleep 30");
    let (id, attempt) = started(&f).await;
    stop(&f, &id, &attempt, "t1", "just words").await;
    let raw = f.call("rail.tree", serde_json::Value::Null).await.unwrap();
    let node = raw
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == id.as_str())
        .unwrap();
    assert!(node.get("card_asks").is_none(), "{node}");
}
