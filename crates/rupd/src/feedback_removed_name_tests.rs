use super::*;

async fn send_note(s: &Setup, from: &str, to: &str) -> Value {
    fail(
        s,
        agent_actor(from),
        "message.send",
        json!({"to": to, "kind": "note", "body": "hello"}),
    )
    .await
}

#[tokio::test]
async fn af18_a_message_to_a_removed_agent_records_no_call() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let gone = mode(&s).await;
    call(&s.daemon, "rail.remove", json!({"id": gone})).await;
    let reply = send_note(&s, &sender, &gone).await;
    assert_eq!(reply["error"]["code"], json!(-32001), "{reply}");
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &sender).await, 0);
}

#[tokio::test]
async fn af18_a_message_to_an_agent_never_held_and_other_failures_still_record() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let reply = send_note(&s, &sender, "9999").await;
    assert_eq!(reply["error"]["code"], json!(-32001), "{reply}");
    assert_eq!(drafts(&s).await.len(), 1);
    let other = missing_agent(&s, &sender, "zz").await;
    assert!(other.get("error").is_some());
    assert_eq!(drafts(&s).await.len(), 2);
    assert_eq!(count(&s, &sender).await, 2);
}

async fn named_mode(s: &Setup, name: &str) -> String {
    let node = call(
        &s.daemon,
        "agent.createMode",
        json!({"name": name, "prompt": "p"}),
    )
    .await;
    node["id"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn af23_a_message_to_a_removed_agents_name_records_no_call() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let gone = named_mode(&s, "Fix Report Dialog").await;
    call(&s.daemon, "rail.remove", json!({"id": gone})).await;
    let reply = send_note(&s, &sender, "Fix Report Dialog").await;
    assert_eq!(reply["error"]["code"], code::NOT_FOUND, "{reply}");
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &sender).await, 0);
}

#[tokio::test]
async fn af23_a_message_to_a_name_never_given_still_records() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let gone = named_mode(&s, "Fix Report Dialog").await;
    call(&s.daemon, "rail.remove", json!({"id": gone})).await;
    let reply = send_note(&s, &sender, "Never Given").await;
    assert_eq!(reply["error"]["code"], code::NOT_FOUND, "{reply}");
    assert_eq!(drafts(&s).await.len(), 1);
    assert_eq!(count(&s, &sender).await, 1);
}

fn removed_cases(id: &str, name: &str) -> Vec<(&'static str, Value)> {
    vec![
        (
            "message.send",
            json!({"to": id, "kind": "note", "body": "hi"}),
        ),
        (
            "message.send",
            json!({"to": name, "kind": "note", "body": "hi"}),
        ),
        ("todo.assign", json!({"id": 1, "owner": id})),
        ("todo.assign", json!({"id": 1, "owner": name})),
        (
            "todo.assign",
            json!({"id": 1, "owner": {"kind": "agent", "id": id}}),
        ),
    ]
}

#[tokio::test]
async fn af25_a_call_naming_a_removed_agent_records_no_call() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let gone = named_mode(&s, "Cut Polling").await;
    call(&s.daemon, "rail.remove", json!({"id": gone})).await;
    for (method, params) in removed_cases(&gone, "Cut Polling") {
        let reply = fail(&s, agent_actor(&sender), method, params.clone()).await;
        assert_eq!(
            reply["error"]["code"],
            code::NOT_FOUND,
            "{method} {params} {reply}"
        );
    }
    assert!(drafts(&s).await.is_empty());
    assert_eq!(count(&s, &sender).await, 0);
}

#[tokio::test]
async fn af25_a_call_naming_an_agent_never_given_still_records() {
    let s = setup(&gh_of("2.103.3"));
    let sender = mode(&s).await;
    let gone = named_mode(&s, "Cut Polling").await;
    call(&s.daemon, "rail.remove", json!({"id": gone})).await;
    for (method, params) in removed_cases("9999", "Never Given") {
        let reply = fail(&s, agent_actor(&sender), method, params.clone()).await;
        assert_eq!(
            reply["error"]["code"],
            code::NOT_FOUND,
            "{method} {params} {reply}"
        );
    }
    assert!(!drafts(&s).await.is_empty());
    assert!(count(&s, &sender).await > 0);
}
