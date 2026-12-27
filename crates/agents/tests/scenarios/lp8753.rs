use contracts::Kind;
use serde_json::json;

use crate::common::{Fixture, status_of};
use crate::cr8718::{COUNT_LAUNCH, idle_agent, launches, message, signal, terminal_of};

const CONVERSATION: &str = "22222222-2222-2222-2222-222222222222";

fn owner_record(f: &Fixture, id: &str) -> std::path::PathBuf {
    f.dir.path().join("owners").join(format!("{id}.json"))
}

fn rail_update(f: &Fixture, sql: &str, params: impl rusqlite::Params) {
    rusqlite::Connection::open(f.dir.path().join("agents.db"))
        .unwrap()
        .execute(sql, params)
        .unwrap();
}

async fn pid_of(f: &Fixture, id: &str) -> Option<u32> {
    f.terminals.program_pid(&terminal_of(f, id).await?)
}

async fn past_channel_deadline(f: &Fixture, id: &str) {
    tokio::time::pause();
    tokio::time::advance(agents::CHANNEL_DEADLINE + std::time::Duration::from_secs(1)).await;
    tokio::task::yield_now().await;
    tokio::time::resume();
    f.core_turn(id).await;
}

async fn end_while_the_core_is_away(f: &mut Fixture, id: &str) {
    f.terminals.keep_core_away(true);
    f.terminals.restart_core().await.unwrap();
    tokio::time::pause();
    crate::a8473e::end_of(f, id).await;
    tokio::time::resume();
    f.terminals.keep_core_away(false);
}

#[tokio::test]
async fn lp8753a_play_on_an_ended_run_attaches_its_live_program() {
    let (mut f, id) = idle_agent().await;
    let (pid, attempt) = (pid_of(&f, &id).await.unwrap(), f.attempt(&id).await);
    std::fs::remove_file(owner_record(&f, &id)).unwrap();
    end_while_the_core_is_away(&mut f, &id).await;
    let cwd = f.dir.path().to_string_lossy().into_owned();
    rail_update(
        &f,
        "UPDATE nodes SET conversation_id = ?1, conversation_cwd = ?2",
        [CONVERSATION, cwd.as_str()],
    );

    f.call("agent.resume", json!({"id": id})).await.unwrap();

    assert_eq!(
        pid_of(&f, &id).await,
        Some(pid),
        "the live program is the run"
    );
    assert_eq!(
        f.attempt(&id).await,
        attempt,
        "the Attempt is the program's label"
    );
    past_channel_deadline(&f, &id).await;
    assert_eq!(message(&f, &id, "after play").await, 1);
    assert_eq!(launches(&f), 1);
}

#[tokio::test]
async fn lp8753a_a_door_start_on_an_ended_run_attaches_its_live_program() {
    let mut f = Fixture::running(&format!("{COUNT_LAUNCH}exec sleep 30"));
    f.terminals.keep_programs_across_restarts().unwrap();
    let ws = f.workstream("ws", None).await;
    f.call("rail.startDoor", json!({"id": ws})).await.unwrap();
    signal(&f, &ws, "SessionStart").await;
    f.until(|_| launches(&f) == 1).await;
    let (pid, attempt) = (pid_of(&f, &ws).await.unwrap(), f.attempt(&ws).await);
    std::fs::remove_file(owner_record(&f, &ws)).unwrap();
    end_while_the_core_is_away(&mut f, &ws).await;

    f.call("rail.startDoor", json!({"id": ws})).await.unwrap();

    assert_eq!(
        pid_of(&f, &ws).await,
        Some(pid),
        "the live program is the run"
    );
    assert_eq!(
        f.attempt(&ws).await,
        attempt,
        "the Attempt is the program's label"
    );
    assert_eq!(launches(&f), 1);
}

#[tokio::test]
async fn lp8753b_open_attaches_a_live_program_with_no_owner_record() {
    let (f, id) = idle_agent().await;
    let (pid, attempt) = (pid_of(&f, &id).await.unwrap(), f.attempt(&id).await);
    std::fs::remove_file(owner_record(&f, &id)).unwrap();
    rail_update(&f, "UPDATE nodes SET attempt = attempt + 4", []);

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    assert_eq!(
        pid_of(&f, &id).await,
        Some(pid),
        "the live program is the run"
    );
    assert_eq!(
        f.attempt(&id).await,
        attempt,
        "the Attempt is the program's label"
    );
    assert_ne!(status_of(&f.tree().await, &id).kind, Kind::Done);
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(owner_record(&f, &id)).unwrap()).unwrap();
    assert_eq!(
        record["attempt"],
        attempt.as_str(),
        "the record names the run"
    );
    assert_eq!(launches(&f), 1);
}

#[tokio::test]
async fn lp8753c_a_reattached_live_program_shows_no_saved_end_status() {
    let (f, id) = idle_agent().await;
    let path = owner_record(&f, &id);
    let mut stored: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    stored["status"] = json!({
        "kind": "error", "label": "exited by signal: not sent by roundup", "since": 0, "finished": "0"
    });
    std::fs::write(&path, stored.to_string()).unwrap();

    let f = f.reopen_over_core();
    assert_eq!(f.agents.reattach_owners().await, vec![id.clone()]);

    assert_ne!(status_of(&f.tree().await, &id).kind, Kind::Error);
    past_channel_deadline(&f, &id).await;
    assert_eq!(status_of(&f.tree().await, &id).kind, Kind::Idle);
    assert_eq!(message(&f, &id, "after the reopen").await, 1);
}

#[tokio::test]
async fn qs5_an_agent_of_a_silent_session_keeps_its_record_and_is_not_started_again() {
    let (f, id) = idle_agent().await;
    let pid = pid_of(&f, &id).await.unwrap();
    let record: serde_json::Value =
        serde_json::from_slice(&std::fs::read(owner_record(&f, &id)).unwrap()).unwrap();
    let session = record["core_id"].as_str().unwrap().split('/').next();
    let marker = format!("herdr-core-silent-{}", session.unwrap());
    let silent = f.terminals.scratch_file(&marker).unwrap();
    std::fs::write(&silent, "").unwrap();
    let cwd = f.dir.path().to_string_lossy().into_owned();
    rail_update(
        &f,
        "UPDATE nodes SET conversation_id = ?1, conversation_cwd = ?2",
        [CONVERSATION, cwd.as_str()],
    );

    let f = f.reopen_over_core();
    tokio::time::pause();
    assert!(f.agents.reattach_owners().await.is_empty());
    tokio::time::resume();
    let mut resumed = std::pin::pin!(f.call("agent.resume", json!({"id": id})));
    let second = std::time::Duration::from_secs(1);
    assert!(tokio::time::timeout(second, &mut resumed).await.is_err());
    tokio::time::pause();
    let refused = resumed.await;
    tokio::time::resume();

    let refused = refused.unwrap_err().message;
    assert!(refused.contains("core_silent"), "{refused}");
    assert!(owner_record(&f, &id).exists(), "the record is gone");
    assert_eq!(launches(&f), 1);
    std::fs::remove_file(silent).unwrap();
    f.call("agent.resume", json!({"id": id})).await.unwrap();
    assert_eq!(pid_of(&f, &id).await, Some(pid));
    assert_eq!(launches(&f), 1);
}
