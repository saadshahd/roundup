use std::sync::Arc;
use std::time::Duration;

use contracts::EventData;
use contracts::agent::{EndedBy, RunEnd};
use serde_json::json;

use crate::common::{Fixture, until_file};

const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";

pub(crate) async fn end_of(f: &mut Fixture, id: &str) -> (RunEnd, String) {
    loop {
        let event = tokio::time::timeout(Duration::from_secs(20), f.events.recv())
            .await
            .expect("no end record")
            .unwrap();
        if let EventData::AgentStatus(status) = event.data
            && status.id == id
            && let Some(end) = status.end
        {
            return (end, status.status.label);
        }
    }
}

#[tokio::test]
async fn a8473e_every_run_end_holds_a_named_cause() {
    let mut stopped = Fixture::running("sleep 30");
    let node = stopped.spawn(None, None).await.unwrap();
    stopped
        .call("agent.stop", json!({"id": node.id}))
        .await
        .unwrap();
    let (end, _) = end_of(&mut stopped, &node.id).await;
    assert_eq!(end.ended_by, EndedBy::UserStop);

    let mut exited = Fixture::running("exit 3");
    let node = exited.spawn(None, None).await.unwrap();
    let (end, _) = end_of(&mut exited, &node.id).await;
    assert_eq!((end.ended_by, end.exit_code), (EndedBy::AgentExit, Some(3)));

    let mut killed = Fixture::running("kill -9 $$");
    let node = killed.spawn(None, None).await.unwrap();
    let (end, _) = end_of(&mut killed, &node.id).await;
    assert_eq!(end.ended_by, EndedBy::HostDied);
}

#[tokio::test]
async fn u8825c_an_outside_signal_is_named_as_one() {
    let mut f = Fixture::running("kill -9 $$");
    let node = f.spawn(None, None).await.unwrap();

    let (_, label) = end_of(&mut f, &node.id).await;

    assert_eq!(label, "exited by signal: not sent by roundup");
}

#[tokio::test]
async fn u8825a_an_ended_agent_node_names_who_ended_it() {
    let mut killed = Fixture::running("kill -9 $$");
    let node = killed.spawn(None, None).await.unwrap();
    end_of(&mut killed, &node.id).await;

    let mut stopped = Fixture::running("sleep 30");
    let kept = stopped.spawn(None, None).await.unwrap();
    let live = stopped.spawn(None, None).await.unwrap();
    stopped
        .call("agent.stop", json!({"id": kept.id}))
        .await
        .unwrap();
    end_of(&mut stopped, &kept.id).await;

    let ended_by = |tree: &[contracts::agent::RailNode], id: &str| {
        tree.iter()
            .find(|n| n.id == id)
            .unwrap()
            .door()
            .unwrap()
            .ended_by
    };
    assert_eq!(
        ended_by(&killed.tree().await, &node.id),
        Some(EndedBy::HostDied)
    );
    let tree = stopped.tree().await;
    assert_eq!(ended_by(&tree, &kept.id), Some(EndedBy::UserStop));
    assert_eq!(ended_by(&tree, &live.id), None);
}

#[tokio::test]
async fn a8473e_a_memory_guard_kill_names_the_guard() {
    let pid_file = tempfile::tempdir().unwrap();
    let pid_path = pid_file.path().join("pid");
    let mut f = Fixture::running(&format!("echo $$ > {}; sleep 30", pid_path.display()));
    let node = f.spawn(None, None).await.unwrap();
    let pid = until_file(&pid_path).await.trim().to_string();
    f.agents.note_guard_end(&node.id);
    std::process::Command::new("kill")
        .args(["-9", &pid])
        .status()
        .unwrap();
    let (end, label) = end_of(&mut f, &node.id).await;
    assert_eq!(end.ended_by, EndedBy::Guard);
    assert!(label.contains("memory guard"), "{label}");
}

async fn timed_out_resume(f: Fixture, signal_attempt: Option<&str>) -> (RunEnd, String) {
    let node = f.spawn(None, None).await.unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let old = node.attempt().unwrap();
    tokio::time::pause();
    let f = Arc::new(f);
    let resuming = {
        let (f, id) = (Arc::clone(&f), node.id.clone());
        tokio::spawn(async move { f.call("agent.resume", json!({"id": id})).await })
    };
    f.until_attempt_changed(&node.id, &old).await;
    if let Some(attempt) = signal_attempt {
        let payload = json!({"hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": "resume"});
        let _ = f
            .call(
                "agent.signal",
                json!({"id": node.id, "attempt": attempt, "payload": payload}),
            )
            .await;
    }
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();
    resuming.await.unwrap().unwrap_err();
    let mut f = Arc::into_inner(f).unwrap();
    let (stop, _) = end_of(&mut f, &node.id).await;
    assert_eq!(stop.ended_by, EndedBy::UserStop);
    end_of(&mut f, &node.id).await
}

#[tokio::test]
async fn a8473e_an_ack_timeout_names_whether_its_start_signal_never_came() {
    let (end, label) = timed_out_resume(Fixture::running("sleep 30"), None).await;
    assert_eq!(end.ended_by, EndedBy::Guard);
    assert!(label.contains("never arrived"), "{label}");
}

#[tokio::test]
async fn a8473e_an_ack_timeout_names_a_start_signal_for_another_attempt() {
    let (end, label) = timed_out_resume(Fixture::running("sleep 30"), Some("1")).await;
    assert_eq!(end.ended_by, EndedBy::Guard);
    assert!(label.contains("another Attempt"), "{label}");
}
