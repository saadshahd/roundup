use contracts::agent::EndedBy;
use serde_json::json;

use crate::a8473e::end_of;
use crate::common::{Fixture, until_file};

async fn program_of(f: &Fixture, pid_path: &std::path::Path) -> (String, String) {
    let node = f.spawn(None, None).await.unwrap();
    (
        node.id.clone(),
        until_file(pid_path).await.trim().to_string(),
    )
}

fn kill(signal: &str, pid: &str) {
    std::process::Command::new("kill")
        .args([signal, pid])
        .status()
        .unwrap();
}

#[tokio::test]
async fn sac1_a_shutdown_names_its_cause_in_the_end_label() {
    for (by, label) in [
        (EndedBy::AppQuit, "exited by signal: ended by an App quit"),
        (
            EndedBy::DaemonRestart,
            "exited by signal: ended by a Daemon restart",
        ),
    ] {
        let dir = tempfile::tempdir().unwrap();
        let pid_path = dir.path().join("pid");
        let mut f = Fixture::running(&format!("echo $$ > {}; sleep 30", pid_path.display()));
        let (id, pid) = program_of(&f, &pid_path).await;
        f.agents.note_shutdown(by).await;
        kill("-9", &pid);
        let (end, shown) = end_of(&mut f, &id).await;
        assert_eq!((end.ended_by, shown.as_str()), (by, label));
    }

    let mut outside = Fixture::running("kill -9 $$");
    let node = outside.spawn(None, None).await.unwrap();
    let (_, shown) = end_of(&mut outside, &node.id).await;
    assert_eq!(shown, "exited by signal: not sent by roundup");
}

#[tokio::test]
async fn sac2_a_restart_keeps_a_waiting_agent_resumable() {
    let dir = tempfile::tempdir().unwrap();
    let pid_path = dir.path().join("pid");
    let f = Fixture::running(&format!("echo $$ > {}; sleep 30", pid_path.display()));
    let (id, pid) = program_of(&f, &pid_path).await;
    let payload = json!({"hook_event_name": "PermissionRequest"});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": f.attempt(&id).await, "payload": payload}),
    )
    .await
    .unwrap();

    let spare = f.agents.note_shutdown(EndedBy::DaemonRestart).await;
    f.agents.exit_running(&spare).await.unwrap();

    assert_eq!(spare.len(), 1);
    assert!(
        std::process::Command::new("kill")
            .args(["-0", &pid])
            .status()
            .unwrap()
            .success(),
        "the waiting Agent's program was signalled"
    );
    assert_eq!(
        f.tree()
            .await
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .door()
            .unwrap()
            .ended_by,
        None
    );
}

#[tokio::test]
async fn sac2_the_guard_and_call_it_a_day_skip_a_needs_you_agent() {
    let dir = tempfile::tempdir().unwrap();
    let pid_path = dir.path().join("pid");
    let f = Fixture::running(&format!("echo $$ > {}; sleep 30", pid_path.display()));
    let (id, _) = program_of(&f, &pid_path).await;
    let guardable = || {
        f.agents
            .guardable_programs()
            .into_iter()
            .map(|(agent, _)| agent)
            .collect::<Vec<_>>()
    };
    assert_eq!(guardable(), vec![id.clone()]);

    let payload = json!({"hook_event_name": "PermissionRequest"});
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": f.attempt(&id).await, "payload": payload}),
    )
    .await
    .unwrap();

    assert_eq!(guardable(), Vec::<String>::new());
}
