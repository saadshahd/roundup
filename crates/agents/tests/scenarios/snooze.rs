use std::collections::HashMap;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use contracts::agent::{RailNode, Role};
use contracts::{EventData, Kind};
use serde_json::json;

use crate::common::{Fixture, status_of};

fn now_ms() -> i64 {
    i64::try_from(
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_millis(),
    )
    .unwrap()
}

fn snoozed(tree: &[RailNode], id: &str) -> Option<i64> {
    match &tree.iter().find(|node| node.id == id).unwrap().role {
        Role::Agent(agent) => agent.snoozed_until,
        _ => panic!("{id} is no Agent"),
    }
}

async fn event(f: &Fixture, id: &str, name: &str) {
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": f.attempt(id).await, "payload": {"hook_event_name": name}}),
    )
    .await
    .unwrap();
}

async fn asking() -> (Fixture, String) {
    let f = Fixture::running("sleep 30");
    let id = f.spawn(None, None).await.unwrap().base.id;
    event(&f, &id, "Stop").await;
    event(&f, &id, "PermissionRequest").await;
    (f, id)
}

async fn snooze(f: &Fixture, id: &str, until: i64) -> Result<serde_json::Value, rpc::RpcError> {
    f.call("agent.snooze", json!({"id": id, "until": until}))
        .await
}

#[tokio::test]
async fn nsz1_snooze_stores_the_time_and_keeps_the_kind_and_holder() {
    let (f, id) = asking().await;
    let other = f.spawn(None, None).await.unwrap().base.id;
    let before = f.tree().await;
    let until = now_ms() + 3_600_000;
    snooze(&f, &id, until).await.unwrap();
    let tree = f.tree().await;
    assert_eq!(snoozed(&tree, &id), Some(until));
    assert_eq!(status_of(&tree, &id).kind, Kind::NeedsYou);
    assert_eq!(snoozed(&tree, &other), None);
    assert_eq!(
        tree.iter().find(|n| n.id == id).unwrap().base.parent,
        before.iter().find(|n| n.id == id).unwrap().base.parent
    );
}

#[tokio::test]
async fn nsz1_snooze_refuses_a_past_time_a_non_ask_and_a_blocked_agent() {
    let (f, id) = asking().await;
    let past = snooze(&f, &id, now_ms() - 1).await.unwrap_err();
    assert!(past.message.contains("past"), "{past}");
    let working = f.spawn(None, None).await.unwrap().base.id;
    event(&f, &working, "UserPromptSubmit").await;
    let later = now_ms() + 3_600_000;
    let err = snooze(&f, &working, later).await.unwrap_err();
    assert!(err.message.contains("no needs-you ask"), "{err}");
    let waiting = f.spawn(None, None).await.unwrap().base.id;
    event(&f, &waiting, "Stop").await;
    f.agents.set_waits(HashMap::from([(waiting.clone(), 4)]));
    let err = snooze(&f, &waiting, later).await.unwrap_err();
    assert!(err.message.contains("waits on"), "{err}");
    assert_eq!(snoozed(&f.tree().await, &id), None);
}

#[tokio::test]
async fn nsz2_the_ask_returns_when_its_time_passes() {
    let (mut f, id) = asking().await;
    snooze(&f, &id, now_ms() + 300).await.unwrap();
    assert!(snoozed(&f.tree().await, &id).is_some());
    f.changed();
    tokio::time::timeout(Duration::from_secs(5), async {
        loop {
            let event = f.events.recv().await.unwrap();
            if matches!(event.data, EventData::RailChanged)
                && snoozed(&f.tree().await, &id).is_none()
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
}

#[tokio::test]
async fn nsz2_an_answer_or_a_kind_change_clears_the_snooze() {
    let (f, id) = asking().await;
    snooze(&f, &id, now_ms() + 3_600_000).await.unwrap();
    event(&f, &id, "UserPromptSubmit").await;
    assert_eq!(snoozed(&f.tree().await, &id), None);
    event(&f, &id, "Stop").await;
    event(&f, &id, "PermissionRequest").await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
    assert_eq!(snoozed(&f.tree().await, &id), None);
}

#[tokio::test]
async fn nsz2_unsnooze_returns_the_ask_at_once() {
    let (f, id) = asking().await;
    snooze(&f, &id, now_ms() + 3_600_000).await.unwrap();
    f.call("agent.unsnooze", json!({"id": id})).await.unwrap();
    assert_eq!(snoozed(&f.tree().await, &id), None);
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::NeedsYou);
}

#[tokio::test]
async fn nsz5_the_ask_state_differs_only_by_the_snooze_field() {
    let (f, id) = asking().await;
    let mut before = f.tree().await;
    snooze(&f, &id, now_ms() + 3_600_000).await.unwrap();
    let mut after = f.tree().await;
    for node in after.iter_mut() {
        if let Role::Agent(agent) = &mut node.role {
            agent.snoozed_until = None;
        }
    }
    for node in before.iter_mut() {
        if let Role::Agent(agent) = &mut node.role {
            agent.snoozed_until = None;
        }
    }
    assert_eq!(before, after);
}
