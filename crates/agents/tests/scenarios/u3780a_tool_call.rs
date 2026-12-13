use contracts::agent::{ToolCallEvent, ToolCallState};
use contracts::{Event, EventData};
use serde_json::json;

use crate::common::Fixture;

async fn signal(f: &Fixture, id: &str, payload: serde_json::Value) {
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": f.attempt(id).await, "payload": payload}),
    )
    .await
    .unwrap();
}

fn calls(f: &mut Fixture) -> Vec<ToolCallEvent> {
    std::iter::from_fn(|| f.events.try_recv().ok())
        .filter_map(|Event { data, .. }| match data {
            EventData::AgentToolCall(call) => Some(*call),
            _ => None,
        })
        .collect()
}

#[tokio::test]
async fn u3780a_calls_stay_with_their_agent() {
    let mut f = Fixture::running("sleep 30");
    let a = f.spawn(None, None).await.unwrap();
    let b = f.spawn(None, None).await.unwrap();
    calls(&mut f);

    let pre = json!({"hook_event_name": "PreToolUse", "tool_use_id": "t1", "tool_name": "Bash", "tool_input": {"command": "just check"}});
    signal(&f, &a.id, pre).await;
    let post = json!({"hook_event_name": "PostToolUse", "tool_use_id": "t1", "tool_response": "ok", "duration_ms": 9});
    signal(&f, &b.id, post.clone()).await;

    let running = calls(&mut f);
    assert_eq!(running.len(), 1);
    assert_eq!(running[0].id, a.id);
    assert_eq!(running[0].call.state, ToolCallState::Running);

    signal(&f, &a.id, post).await;
    let done = calls(&mut f);
    assert_eq!(done.len(), 1);
    assert_eq!(done[0].call.duration_ms, Some(9));

    let tree = f.tree().await;
    let of = |id: &str| {
        tree.iter()
            .find(|n| n.id == id)
            .unwrap()
            .tool_call()
            .cloned()
    };
    assert_eq!(of(&a.id).unwrap().state, ToolCallState::Done);
    assert_eq!(of(&b.id), None);
}

#[tokio::test]
async fn a3360a_a_megabyte_tool_name_is_cut_to_64_characters() {
    let mut f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    calls(&mut f);
    signal(
        &f,
        &node.id,
        json!({"hook_event_name": "PreToolUse", "tool_use_id": "long", "tool_name": "a".repeat(1_000_000), "tool_input": {"command": "unchanged"}}),
    )
    .await;

    let announced = calls(&mut f);
    assert_eq!(announced.len(), 1);
    assert_eq!(announced[0].call.tool.chars().count(), 64);
    assert_eq!(announced[0].call.tool, "a".repeat(64));
    let tree = f.tree().await;
    let call = tree
        .iter()
        .find(|n| n.id == node.id)
        .unwrap()
        .tool_call()
        .unwrap();
    assert_eq!(call, &announced[0].call);
    assert_eq!(call.summary, None);
    assert!(call.arguments.contains("unchanged"));
}

#[tokio::test]
async fn a3360a_the_cut_falls_on_a_character_boundary() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    let boundary = "a".repeat(63) + "🦀";
    for (name, expected) in [
        (boundary.clone() + "discarded", boundary.clone()),
        (boundary.clone(), boundary),
        ("a".repeat(64), "a".repeat(64)),
        ("Bash".to_owned(), "Bash".to_owned()),
    ] {
        signal(
            &f,
            &node.id,
            json!({"hook_event_name": "PreToolUse", "tool_use_id": "boundary", "tool_name": name, "tool_input": {"command": "echo unchanged"}}),
        )
        .await;
        let tree = f.tree().await;
        let call = tree
            .iter()
            .find(|n| n.id == node.id)
            .unwrap()
            .tool_call()
            .unwrap();
        assert_eq!(call.tool, expected);
        if name == "Bash" {
            assert_eq!(call.summary.as_deref(), Some("echo unchanged"));
        }
    }
}

#[tokio::test]
async fn u3780a_a_tool_call_and_the_exit_status_carry_the_injected_clock() {
    const NOW: i64 = 4_242_424;
    let mut f = Fixture::running("sleep 0.5; exit 3");
    f.agents = f.agents.with_clock(|| NOW);
    let node = f.spawn(None, None).await.unwrap();
    calls(&mut f);
    signal(
        &f,
        &node.id,
        json!({"hook_event_name": "PreToolUse", "tool_use_id": "t1", "tool_name": "Bash", "tool_input": {"command": "ls"}}),
    )
    .await;
    assert_eq!(calls(&mut f)[0].call.started, NOW);

    let tree = f
        .until(|t| crate::common::status_of(t, &node.id).kind == contracts::Kind::Error)
        .await;
    assert_eq!(crate::common::status_of(&tree, &node.id).since, NOW);
}
