use std::time::Duration;

use agents::ASLEEP;
use contracts::agent::{EndedBy, RailNode, Wait, WaitKind};
use contracts::{EventData, Kind};
use serde_json::{Value, json};

use crate::common::Fixture;
use crate::ise8838::idle_job;
use crate::resume::CONVERSATION;

const PROGRAM: &str = "echo kept line; echo $$ > pid; exec sleep 300";

async fn node(f: &Fixture, id: &str) -> RailNode {
    f.tree().await.into_iter().find(|n| n.id == id).unwrap()
}

async fn idle_door(f: &Fixture) -> String {
    let id = f.workstream("ship", None).await;
    f.call("rail.startDoor", json!({"id": id})).await.unwrap();
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    let attempt = f.attempt(&id).await;
    for event in ["UserPromptSubmit", "Stop"] {
        f.signal_payload(&id, &attempt, json!({"hook_event_name": event}))
            .await
            .unwrap();
    }
    id
}

fn unmoved(node: &RailNode) -> Vec<Value> {
    let node = serde_json::to_value(node).unwrap();
    [
        "/name",
        "/order",
        "/parent",
        "/worktree",
        "/attempt",
        "/conversation",
        "/has_conversation",
        "/waits",
        "/status/kind",
        "/status/finished",
    ]
    .map(|kept| node.pointer(kept).cloned().unwrap_or_default())
    .into()
}

async fn ends(f: &mut Fixture, id: &str) -> (usize, usize) {
    let (mut statuses, mut completions) = (0, 0);
    while let Ok(event) = tokio::time::timeout(Duration::from_millis(300), f.events.recv()).await {
        match event.unwrap().data {
            EventData::AgentStatus(status) if status.id == id => {
                assert!(!status.ended);
                assert_eq!(status.status.label, ASLEEP);
                statuses += 1;
            }
            EventData::AgentCompleted(_) => completions += 1,
            _ => {}
        }
    }
    (statuses, completions)
}

#[tokio::test]
async fn asl5_a_sleep_keeps_the_agent_and_its_kind() {
    for role in ["job", "consult", "door"] {
        let mut f = Fixture::running(PROGRAM);
        let id = match role {
            "door" => idle_door(&f).await,
            role => idle_job(&f, role).await.0,
        };
        let wait = Wait {
            id: "wake:1".into(),
            kind: WaitKind::Wake,
            name: "builder".into(),
            command: None,
            endable: true,
            since: Some(1),
        };
        f.agents.set_waits([(id.clone(), 1)].into()).await;
        f.agents
            .set_listed_waits([(id.clone(), vec![wait])].into())
            .await;
        let awake = node(&f, &id).await;
        f.events = f.bus.subscribe();

        f.agents.sleep_for_test(&id).await.unwrap();

        assert_eq!(ends(&mut f, &id).await, (1, 0), "{role}");
        let asleep = node(&f, &id).await;
        assert_eq!(unmoved(&asleep), unmoved(&awake), "{role}");
        assert_eq!(awake.status().unwrap().kind, Kind::Blocked);
        let status = asleep.status().unwrap();
        assert_eq!(status.label, ASLEEP);
        assert!(status.since >= awake.status().unwrap().since);
        let door = asleep.door().unwrap();
        assert_eq!(door.ended_by, Some(EndedBy::Asleep));
        assert!(door.can_resume);
        assert_eq!(door.terminal_id, None);
        assert_eq!(door.waits.len(), 2);
    }
}

#[tokio::test]
async fn asl16_the_kept_output_outlives_the_program() {
    let f = Fixture::running(PROGRAM);
    let (id, _) = idle_job(&f, "job").await;
    f.agents.sleep_for_test(&id).await.unwrap();

    let kept = node(&f, &id).await.door().unwrap().kept_terminal.clone();
    let screen = f.terminals.read_screen(&kept.unwrap(), None).unwrap();
    assert!(format!("{screen:?}").contains("kept line"));

    let f = f.reopen();
    assert_eq!(node(&f, &id).await.door().unwrap().kept_terminal, None);
}
