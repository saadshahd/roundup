#![allow(clippy::disallowed_methods)]
use std::path::Path;

use serde_json::{Value, json};

use crate::Daemon;
use crate::auto_tests::{as_door, call, door};
use crate::settlement::{Settlements, settle_all};
use crate::tests::daemon_with_launcher;

const CONVERSATION: &str = "00000000-0000-4000-8000-00000000a517";

fn open(project: &Path) -> Daemon {
    use std::os::unix::fs::PermissionsExt;
    let fake = project.join("fake-claude");
    std::fs::write(
        &fake,
        format!(
            "#!/bin/sh\ncase \"$1\" in\n--version) echo '2.1.300 (Claude Code)'; exit 0;;\n\
             plugin) echo 'Q11 runtime hook closure: 1 pass'; exit 0;;\nesac\n\
             echo start >> {}/launches\nexec sleep 300\n",
            project.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    daemon_with_launcher(
        project,
        &project.join("data"),
        agents::claude_code::Launcher::new(
            fake.to_str().unwrap(),
            project.join("claude.json"),
            rup,
            None,
        ),
    )
}

fn launches(project: &Path) -> usize {
    std::fs::read_to_string(project.join("launches"))
        .unwrap_or_default()
        .lines()
        .count()
}

async fn listening(daemon: &Daemon) -> tokio::task::JoinSet<()> {
    let (first_turn, mut first) = tokio::sync::mpsc::channel(1);
    let mut set = tokio::task::JoinSet::new();
    set.spawn(crate::ask_holds::keep(
        daemon.bus.subscribe(),
        std::sync::Arc::clone(&daemon.agents),
        daemon.reader(),
        std::sync::Arc::clone(&daemon.sender),
        std::sync::Arc::default(),
        first_turn,
    ));
    first.recv().await;
    set
}

async fn node(daemon: &Daemon, id: &str) -> Value {
    call(daemon, "rail.tree", Value::Null)
        .await
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap()
        .clone()
}

async fn quiet(daemon: &Daemon, id: &str) {
    let attempt = node(daemon, id).await["attempt"].clone();
    for payload in [
        json!({"hook_event_name":"SessionStart","session_id":CONVERSATION,"source":"startup"}),
        json!({"hook_event_name":"UserPromptSubmit","prompt":"go"}),
        json!({"hook_event_name":"Stop"}),
    ] {
        call(
            daemon,
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":payload}),
        )
        .await;
    }
}

async fn child(daemon: &Daemon, project: &Path, door: &str, role: &str) -> String {
    let id = as_door(
        daemon,
        door,
        "agent.spawn",
        json!({"cwd":project,"role":role,"order":{"kind":"work","ask":"ask","limits":[]}}),
    )
    .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    quiet(daemon, &id).await;
    id
}

fn kept(node: &Value) -> Value {
    json!([
        node["id"],
        node["status"],
        node["ended_by"],
        node["can_resume"],
        node["waits"],
        node["undelivered"],
        node["worktree"]
    ])
}

#[tokio::test]
async fn asl5_settle_clear_and_sweep_leave_an_asleep_agent() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = child(&daemon, project.path(), &door, "job").await;
    let consult = child(&daemon, project.path(), &door, "consult").await;
    as_door(&daemon, &door, "agent.wake", json!({"ids":[job]})).await;
    let _listening = listening(&daemon).await;
    for id in [&job, &consult] {
        daemon.agents.sleep_for_test(id).await.unwrap();
    }
    let before = [node(&daemon, &job).await, node(&daemon, &consult).await];
    let waits = node(&daemon, &door).await["waits"].clone();
    assert_eq!(waits.as_array().unwrap().len(), 1);

    let store = Settlements::in_memory().unwrap().without_quiet();
    let reader = daemon.reader();
    let messages = daemon.sender.get().unwrap().clone();
    let state = reader.load_state().await.unwrap();
    settle_all(&reader, &messages, &store, &state).await;
    let cleared = as_door(
        &daemon,
        &door,
        "workstream.clear_finished",
        json!({"id":door,"agents":[job]}),
    )
    .await;

    assert_eq!(cleared["cleared"], json!([]), "{cleared}");
    assert_eq!(node(&daemon, &job).await, before[0]);
    assert_eq!(node(&daemon, &consult).await, before[1]);
    assert_eq!(node(&daemon, &door).await["waits"], waits);
}

#[tokio::test]
async fn asl6_a_restart_keeps_asleep_agents_asleep() {
    let project = tempfile::tempdir().unwrap();
    let daemon = open(project.path());
    let door = door(&daemon).await;
    quiet(&daemon, &door).await;
    let job = child(&daemon, project.path(), &door, "job").await;
    let consult = child(&daemon, project.path(), &door, "consult").await;
    let old = child(&daemon, project.path(), &door, "job").await;
    as_door(&daemon, &consult, "agent.wake", json!({"ids":[job]})).await;
    let listeners = listening(&daemon).await;
    call(
        &daemon,
        "message.send",
        json!({"to":job,"kind":"note","body":"later"}),
    )
    .await;
    for id in [&job, &consult, &old, &door] {
        daemon.agents.sleep_for_test(id).await.unwrap();
    }
    let mut before = Vec::new();
    for id in [&job, &consult, &door] {
        before.push(kept(&node(&daemon, id).await));
    }
    let pending = call(&daemon, "message.list", json!({"to":job})).await;
    assert_eq!(pending[0]["status"], "pending", "{pending}");
    let started = launches(project.path());
    drop((listeners, daemon));
    let db = rusqlite::Connection::open(project.path().join("data/project.db")).unwrap();
    db.execute(
        "UPDATE nodes SET run_end = json_remove(json_set(run_end, '$.end.ended_by', 'idle'), '$.status') WHERE id = ?1",
        [&old],
    )
    .unwrap();
    drop(db);

    let daemon = open(project.path());
    let _listening = listening(&daemon).await;

    for (id, before) in [&job, &consult, &door].into_iter().zip(before) {
        assert_eq!(kept(&node(&daemon, id).await), before);
    }
    let old = node(&daemon, &old).await;
    assert_eq!(old["ended_by"], "asleep", "{old}");
    assert_eq!(old["status"]["kind"], "idle", "{old}");
    assert_eq!(old["status"]["label"], agents::ASLEEP, "{old}");
    let after = call(&daemon, "message.list", json!({"to":job})).await;
    assert_eq!(after.as_array().unwrap().len(), 1, "{after}");
    for field in ["id", "body", "status"] {
        assert_eq!(after[0][field], pending[0][field], "{after}");
    }
    assert_eq!(launches(project.path()), started);
}
