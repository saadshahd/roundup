use std::sync::Arc;
use std::time::Duration;

use contracts::Kind;
use contracts::agent::RailNode;
use rpc::Module;
use rpc::code;
use serde_json::{Value, json};

use crate::common::Fixture;

pub(crate) const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";
const OTHER_CONVERSATION: &str = "22222222-2222-2222-2222-222222222222";

impl Fixture {
    pub(crate) async fn signal_payload(
        &self,
        id: &str,
        attempt: &str,
        payload: Value,
    ) -> Result<Value, rpc::RpcError> {
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await
    }

    pub(crate) async fn session_start(
        &self,
        id: &str,
        conversation: &str,
        source: &str,
    ) -> Result<Value, rpc::RpcError> {
        let attempt = self.attempt(id).await;
        self.signal_payload(
            id,
            &attempt,
            json!({"hook_event_name": "SessionStart", "session_id": conversation, "source": source}),
        )
        .await
    }

    pub(crate) async fn resume(&self, id: &str) -> Result<RailNode, rpc::RpcError> {
        let node = self.call("agent.resume", json!({"id": id})).await?;
        Ok(serde_json::from_value(node).unwrap())
    }

    pub(crate) fn can_resume(&self, tree: &[RailNode], id: &str) -> bool {
        tree.iter().find(|n| n.id == id).expect("node").can_resume()
    }

    pub async fn until_attempt_changed(&self, id: &str, old: &str) -> Vec<RailNode> {
        self.until(|tree| {
            tree.iter().find(|n| n.id == id).and_then(|n| n.attempt())
                != contracts::agent::Ordinal::parse(old)
        })
        .await
    }
}

pub(crate) async fn exited_with_conversation(f: &Fixture, conversation: &str) -> RailNode {
    let node = f.spawn(None, None).await.unwrap();
    f.session_start(&node.id, conversation, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    f.tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap()
}

#[tokio::test]
async fn a21_a_session_start_saves_the_conversation_so_an_exited_agent_can_resume() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;

    assert!(node.can_resume());
}

#[tokio::test]
async fn a21_a_running_agent_cannot_resume_even_with_saved_data() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();

    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();

    let tree = f.tree().await;
    assert!(!f.can_resume(&tree, &node.id));
}

#[tokio::test]
async fn a21_a_non_uuid_session_id_is_not_saved() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();

    f.session_start(&node.id, "not-a-uuid", "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();

    let tree = f.tree().await;
    assert!(!f.can_resume(&tree, &node.id));
}

#[tokio::test]
async fn a21_a_later_session_start_overrides_the_earlier_saved_conversation() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();

    f.session_start(&node.id, OTHER_CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();

    let f = Arc::new(f);
    let old_attempt = f.attempt(&node.id).await;
    let id = node.id.clone();
    let resuming = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;
    f.session_start(&id, OTHER_CONVERSATION, "resume")
        .await
        .unwrap();
    let resumed = resuming.await.unwrap().unwrap();

    assert!(resumed.terminal_id().is_some());
}

#[tokio::test]
async fn a21_a_failed_save_while_parked_fails_the_whole_spawn() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let config = crate::common::hold_starts(&f);
    let spawning = {
        let f = Arc::clone(&f);
        let cwd = f.dir.path().to_string_lossy().into_owned();
        tokio::spawn(async move {
            f.call(
                "agent.spawn",
                json!({"cwd": cwd, "prompt": null, "parent": null}),
            )
            .await
        })
    };
    let id = f
        .until(|tree| !tree.is_empty())
        .await
        .first()
        .map(|n| n.id.clone())
        .expect("the node exists while its launch is parked");
    let db = rusqlite::Connection::open(f.dir.path().join("agents.db")).unwrap();
    db.execute_batch("CREATE TRIGGER fail_save BEFORE UPDATE OF conversation_id ON nodes BEGIN SELECT RAISE(ABORT,'save refused'); END; CREATE TRIGGER fail_delete BEFORE DELETE ON nodes BEGIN SELECT RAISE(ABORT,'delete refused'); END;").unwrap();
    f.signal_payload(
        &id,
        "1",
        json!({"hook_event_name": "SessionStart", "session_id": CONVERSATION, "source": "startup"}),
    )
    .await
    .unwrap();
    crate::common::release(config).await;

    let result = spawning.await.unwrap();

    db.execute_batch("DROP TRIGGER fail_save; DROP TRIGGER fail_delete;")
        .unwrap();
    assert!(
        result.is_err(),
        "a parked conversation save failure must fail the spawn"
    );
    tokio::time::timeout(Duration::from_secs(2), async {
        while f.terminals.list().await.iter().any(|t| t.running) {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("failed parked save must reap its actual Terminal");
    assert_eq!(
        f.tree().await.len(),
        1,
        "exactly the orphaned node remains, refused its own cleanup"
    );
}

#[tokio::test]
async fn a22_resume_launches_with_resume_flag_and_promotes_on_ack() {
    let f = Fixture::running("echo \"$@\" > argv.txt; sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();

    let resuming = {
        let f = Arc::clone(&f);
        let id = node.id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    let pending = f.until_attempt_changed(&node.id, &old_attempt).await;
    assert!(
        !f.can_resume(&pending, &node.id),
        "pending while unacknowledged"
    );
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();

    let resumed = resuming.await.unwrap().unwrap();

    assert_ne!(
        resumed
            .attempt()
            .as_ref()
            .map(contracts::agent::Ordinal::as_str),
        Some(old_attempt.as_str())
    );
    assert!(resumed.terminal_id().is_some());
    assert_eq!(resumed.status().map(|s| s.kind), Some(Kind::Idle));
    assert_eq!(resumed.id, node.id);
    assert_eq!(resumed.name, node.name);
    assert_eq!(resumed.parent, node.parent);
    let argv = until_resumed(&f).await;
    assert!(argv.contains(&format!("--resume {CONVERSATION}")));
}

#[tokio::test]
async fn a22_an_id_that_is_not_an_agent_is_conflict() {
    let f = Fixture::running("sleep 30");
    let workstream = f.workstream("r", None).await;

    let err = f.resume(&workstream).await.unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
}

#[tokio::test]
async fn a22_an_unknown_id_is_not_found() {
    let f = Fixture::running("sleep 30");

    let err = f.resume("999").await.unwrap_err();

    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test]
async fn a22_a_running_agent_cannot_be_resumed() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();

    let err = f.resume(&node.id).await.unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
}

#[tokio::test]
async fn a22_an_exited_agent_with_no_saved_conversation_cannot_be_resumed() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();

    let err = f.resume(&node.id).await.unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
}

#[tokio::test]
async fn a22_a_concurrent_resume_is_conflict() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let id = node.id.clone();
    let first = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;

    let second = f.resume(&id).await;

    assert_eq!(second.unwrap_err().code, code::CONFLICT);
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    first.await.unwrap().unwrap();
}

#[tokio::test]
async fn a22_stop_during_a_pending_resume_is_conflict_and_resume_still_resolves() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let id = node.id.clone();
    let resuming = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;

    let stop = f.call("agent.stop", json!({"id": id})).await;

    assert_eq!(stop.unwrap_err().code, code::CONFLICT);
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    resuming.await.unwrap().unwrap();
}

#[tokio::test]
async fn a22_a_failed_launch_rolls_back_to_the_old_node() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let before = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap();
    std::fs::remove_file(f.dir.path().join("fake-claude")).unwrap();

    let err = f.resume(&node.id).await.unwrap_err();

    let after = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap();
    assert_ne!(err.code, code::NOT_FOUND);
    assert!(after.can_resume(), "the old node must stay resumable");
    assert_eq!(after.terminal_id(), before.terminal_id());
    assert_eq!(after.status(), before.status());
}

#[tokio::test]
async fn a22_can_resume_survives_a_reopen() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    assert!(
        f.tree()
            .await
            .into_iter()
            .find(|n| n.id == node.id)
            .unwrap()
            .can_resume()
    );

    let f = f.reopen();

    let tree = f.tree().await;
    let reopened = tree.iter().find(|n| n.id == node.id).unwrap();
    assert!(reopened.can_resume());
    assert_eq!(reopened.terminal_id(), None);
}

#[tokio::test]
#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn a22_no_acknowledgement_within_ten_seconds_times_out_and_rolls_back() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    tokio::time::pause();
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let id = node.id.clone();

    let resuming = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;
    tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(300)))
        .await
        .unwrap();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();

    let err = resuming.await.unwrap().unwrap_err();

    assert_eq!(err.code, code::CONFLICT);
    assert!(
        err.message.contains("acknowledge failed") && err.message.contains("no start signal"),
        "{}",
        err.message
    );
    let tree = f.tree().await;
    let after = tree.iter().find(|n| n.id == id).unwrap();
    assert!(after.can_resume());
    assert_eq!(after.terminal_id(), None);
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn parked_as_not_the_ack(session_id: &str, source: &str) {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    tokio::time::pause();
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let id = node.id.clone();
    let resuming = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;

    f.session_start(&id, session_id, source).await.unwrap();
    tokio::task::spawn_blocking(|| std::thread::sleep(Duration::from_millis(300)))
        .await
        .unwrap();
    tokio::time::advance(Duration::from_secs(11)).await;
    tokio::time::resume();

    let err = resuming.await.unwrap().unwrap_err();
    assert_eq!(err.code, code::CONFLICT, "{err}");
}

#[tokio::test]
async fn a22_an_ack_with_the_wrong_source_is_parked_not_promoted() {
    parked_as_not_the_ack(CONVERSATION, "startup").await;
}

#[tokio::test]
async fn a22_an_ack_naming_a_different_conversation_is_parked_not_promoted() {
    parked_as_not_the_ack(OTHER_CONVERSATION, "resume").await;
}

#[tokio::test]
async fn a22_a_mismatched_signal_parked_before_the_real_ack_still_lets_it_resolve() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let id = node.id.clone();
    let resuming = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;

    f.session_start(&id, OTHER_CONVERSATION, "resume")
        .await
        .unwrap();
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();

    let resumed = resuming.await.unwrap().unwrap();
    assert!(resumed.terminal_id().is_some());
}

#[tokio::test]
async fn a22_resume_in_a_worktree_subfolder_keeps_the_saved_subfolder_not_the_worktree_root() {
    let f = Fixture::in_git_project("sleep 30", agents::worktree::Git::from_env());
    f.call(
        "project.setWorktrees",
        json!({"on": true, "check": Value::Null}),
    )
    .await
    .unwrap();
    let sub = f.dir.path().join("sub");
    std::fs::create_dir_all(&sub).unwrap();
    std::fs::write(sub.join("keep.txt"), "x").unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .current_dir(f.dir.path())
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    };
    git(&["add", "sub/keep.txt"]);
    git(&["commit", "-q", "-m", "add sub"]);

    let spawned = f
        .call(
            "agent.spawn",
            json!({"cwd": sub.to_string_lossy(), "prompt": Value::Null, "parent": Value::Null}),
        )
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(spawned).unwrap();
    let worktree_path = std::path::PathBuf::from(&node.worktree().unwrap().path);
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let f = Arc::new(f);
    let old_attempt = node.attempt().unwrap();
    let id = node.id.clone();
    let resuming = {
        let f = Arc::clone(&f);
        let id = id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old_attempt).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();

    let resumed = resuming.await.unwrap().unwrap();

    let terminal_id = resumed.terminal_id().unwrap();
    let cwd = f
        .terminals
        .list()
        .await
        .into_iter()
        .find(|t| t.id == terminal_id)
        .unwrap()
        .cwd;
    assert_eq!(cwd, worktree_path.join("sub").to_string_lossy());
}

async fn until_resumed(f: &Fixture) -> String {
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    for _ in 0..500 {
        let text = std::fs::read_to_string(f.dir.path().join("argv.txt")).unwrap_or_default();
        if text.split_inclusive('\n').any(|line| {
            line.ends_with('\n')
                && line
                    .split_whitespace()
                    .zip(line.split_whitespace().skip(1))
                    .any(|(flag, value)| flag == "--resume" && value == CONVERSATION)
        }) {
            return text;
        }
        tick.tick().await;
    }
    panic!("no launch ever resumed");
}

#[tokio::test]
async fn a24_a_resume_whose_run_is_gone_presents_a_live_status_revision() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = Arc::new(f.reopen());
    let old_attempt = node.attempt().unwrap();

    let resuming = {
        let f = Arc::clone(&f);
        let id = node.id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    let tree = f.until_attempt_changed(&node.id, &old_attempt).await;
    let pending = tree.iter().find(|n| n.id == node.id).unwrap();

    assert!(
        pending.status_revision().is_some(),
        "a pending resume is not a permanently ended node"
    );
    assert_ne!(pending.status().map(|s| s.kind), Some(Kind::Done));
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    resuming.await.unwrap().unwrap();
}

#[tokio::test]
async fn r16_resume_availability_is_gated_by_the_current_attempt() {
    let f = Arc::new(Fixture::running("sleep 30"));
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let old = node.attempt().unwrap();
    assert!(node.can_resume());
    let resuming = {
        let f = Arc::clone(&f);
        let id = node.id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    let tree = f.until_attempt_changed(&node.id, &old).await;
    let pending = tree.iter().find(|n| n.id == node.id).unwrap();
    assert!(!pending.can_resume());
    assert_eq!(
        pending
            .status_revision()
            .as_ref()
            .map(contracts::agent::Ordinal::as_str),
        Some("1")
    );
    assert_eq!(pending.status().unwrap().label, "starting");
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    let running = resuming.await.unwrap().unwrap();
    assert!(!running.can_resume());
    assert_eq!(
        f.tree()
            .await
            .into_iter()
            .find(|n| n.id == node.id)
            .unwrap(),
        running
    );
}

#[tokio::test]
async fn r16_reopened_rail_keeps_resume_data_without_live_presentation() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = f.reopen();
    let reopened = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap();
    assert!(reopened.can_resume());
    assert_eq!(reopened.attempt(), node.attempt());
    assert_eq!(reopened.status().unwrap().kind, Kind::Done);
    assert!(reopened.status_revision().is_none());
    assert!(reopened.terminal_id().is_none());
    assert!(reopened.channel().is_none());
    assert!(reopened.stray().is_empty());
    assert_eq!(reopened.work(), node.work());
    assert_eq!(reopened.model(), node.model());
    assert_eq!(reopened.effort(), node.effort());
}

async fn resume_in_mode(f: &Arc<Fixture>, node: &RailNode, mode: Option<&str>) -> RailNode {
    let pending = {
        let f = Arc::clone(f);
        let id = node.id.clone();
        let mode = mode.map(str::to_owned);
        tokio::spawn(async move {
            let mut params = json!({"id": id});
            if let Some(mode) = mode {
                params["mode"] = json!(mode);
            }
            f.call("agent.resume", params).await
        })
    };
    f.until_attempt_changed(&node.id, node.attempt().unwrap().as_str())
        .await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    serde_json::from_value(pending.await.unwrap().unwrap()).unwrap()
}

#[path = "resume/modes.rs"]
mod modes;

#[path = "resume/door.rs"]
pub(crate) mod door;
use door::{exited_door, start_door};

#[path = "resume/history.rs"]
mod history;

#[path = "resume/fresh.rs"]
mod fresh;

#[path = "resume/conversion.rs"]
mod conversion;

pub(crate) mod holder;
mod start_settings;

#[tokio::test]
async fn a5213_an_exited_workstream_resumes_in_its_last_mode() {
    let f = Arc::new(Fixture::running(
        "echo \"$@\" >> \"$(dirname \"$0\")/argv.txt\"; sleep 30",
    ));
    let door = exited_door(&f).await;
    let id = door.id.clone();

    let normal = {
        let old = door.attempt().unwrap();
        let task = {
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.resume(&id).await })
        };
        f.until_attempt_changed(&id, &old).await;
        task
    };
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    let resumed = normal.await.unwrap().unwrap();
    assert_eq!(resumed.kind(), door.kind());
    assert!(resumed.terminal_id().is_some());
    let argv = until_resumed(&f).await;
    assert!(!argv.contains("--dangerously-skip-permissions"), "{argv}");

    f.call("agent.stop", json!({"id": id})).await.unwrap();
    let old = f.attempt(&id).await;
    let yolo = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move {
            f.call("agent.resume", json!({"id": id, "mode": "yolo"}))
                .await
        })
    };
    f.until_attempt_changed(&id, &old).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    yolo.await.unwrap().unwrap();
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    std::fs::remove_file(f.dir.path().join("argv.txt")).unwrap();
    let old = f.attempt(&id).await;
    let plain = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    plain.await.unwrap().unwrap();
    let argv = until_resumed(&f).await;
    assert!(argv.contains("--dangerously-skip-permissions"), "{argv}");
}

#[tokio::test]
async fn a5213_a_workstream_without_data_or_running_is_refused_by_kind() {
    let f = Fixture::running("sleep 30");
    let bare = f.workstream("bare", None).await;
    let err = f.resume(&bare).await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert!(!err.message.contains("is not an Agent"), "{}", err.message);

    let missing = f.resume("nope").await.unwrap_err();
    assert_eq!(missing.code, code::NOT_FOUND);

    let ws = f.workstream("live", None).await;
    f.call("rail.startDoor", json!({"id": ws})).await.unwrap();
    f.session_start(&ws, CONVERSATION, "startup").await.unwrap();
    let err = f.resume(&ws).await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert!(!err.message.contains("is not an Agent"), "{}", err.message);
}

#[tokio::test]
async fn a5213_can_resume_matches_the_guard() {
    let f = Fixture::running("sleep 30");
    let exited_agent = exited_with_conversation(&f, CONVERSATION).await;
    let running = f.spawn(None, None).await.unwrap();
    f.session_start(&running.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let door = exited_door(&f).await;
    let bare = f.workstream("bare", None).await;
    let tree = f.tree().await;
    let f = Arc::new(f);
    for id in [&exited_agent.id, &running.id, &door.id, &bare] {
        if f.can_resume(&tree, id) {
            let old = f.attempt(id).await;
            let call = {
                let (f, id) = (Arc::clone(&f), id.clone());
                tokio::spawn(async move { f.resume(&id).await })
            };
            f.until_attempt_changed(id, &old).await;
            f.session_start(id, CONVERSATION, "resume").await.unwrap();
            call.await.unwrap().expect("an offered resume is accepted");
        } else {
            let err = f
                .resume(id)
                .await
                .expect_err("an unoffered resume is refused");
            assert_eq!(err.code, code::CONFLICT, "{id}");
        }
    }
    assert!(f.can_resume(&tree, &exited_agent.id) && f.can_resume(&tree, &door.id));
    assert!(!f.can_resume(&tree, &running.id) && !f.can_resume(&tree, &bare));
}

#[tokio::test]
async fn ap1_an_agent_resumes_a_finished_agent() {
    let f = Fixture::running("sleep 30");
    let door = f.workstream("Door", None).await;
    let node = f.spawn(Some(&door), None).await.unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let f = Arc::new(f.reopen());
    let before = f.attempt(&node.id).await;
    let pending = {
        let f = Arc::clone(&f);
        let (id, door) = (node.id.clone(), door.clone());
        tokio::spawn(async move {
            f.agents
                .call(&agent_ctx(&f, &door), "agent.resume", json!({"id": id}))
                .await
        })
    };
    f.until_attempt_changed(&node.id, &before).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();
    let resumed: RailNode = serde_json::from_value(pending.await.unwrap().unwrap()).unwrap();
    assert_eq!(resumed.id, node.id);
    assert_ne!(
        resumed
            .attempt()
            .as_ref()
            .map(contracts::agent::Ordinal::as_str),
        Some(before.as_str())
    );
}

#[tokio::test]
async fn a5335c_resume_without_a_saved_conversation_starts_nothing() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    let before = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap();
    let err = f.resume(&node.id).await.unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    let after = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap();
    assert_eq!(after.attempt(), before.attempt());
    assert_eq!(after.terminal_id(), None);
}

#[tokio::test]
async fn u6260b_resume_keeps_the_conversation_admitted() {
    for (had_input, admitted) in [(true, true), (false, false)] {
        let f = Arc::new(Fixture::running("sleep 30"));
        let node = f.spawn(None, None).await.unwrap();
        f.session_start(&node.id, CONVERSATION, "startup")
            .await
            .unwrap();
        if had_input {
            let attempt = f.attempt(&node.id).await;
            f.signal_payload(
                &node.id,
                &attempt,
                json!({"hook_event_name": "UserPromptSubmit", "prompt": "earlier request"}),
            )
            .await
            .unwrap();
        }
        assert_eq!(f.agents.input_started(&node.id), had_input);
        f.call("agent.stop", json!({"id": node.id})).await.unwrap();
        let node = f
            .tree()
            .await
            .into_iter()
            .find(|n| n.id == node.id)
            .unwrap();
        resume_in_mode(&f, &node, None).await;
        assert_eq!(f.agents.input_started(&node.id), admitted);
    }
}

pub(crate) fn agent_ctx(f: &Fixture, id: &str) -> rpc::Ctx {
    let mut ctx = f.ctx();
    ctx.actor = contracts::Actor {
        kind: contracts::ActorKind::Agent,
        id: id.to_owned(),
        parent: None,
    };
    ctx
}

async fn working_job(f: &Fixture, door: &str) -> RailNode {
    let job = f.spawn_as(door, Some(door)).await.unwrap();
    f.session_start(&job.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.signal_payload(
        &job.id,
        &f.attempt(&job.id).await,
        json!({"hook_event_name": "UserPromptSubmit"}),
    )
    .await
    .unwrap();
    job
}

#[tokio::test(flavor = "multi_thread")]
async fn dcr2_resume_without_mode_takes_a_cut_off_job() {
    let f = Fixture::running("sleep 30");
    let door = f.workstream("Door", None).await;
    let cut = working_job(&f, &door).await;
    let reported = working_job(&f, &door).await;
    let stopped = working_job(&f, &door).await;
    f.call("agent.stop", json!({"id": stopped.id}))
        .await
        .unwrap();
    let reported_attempt = f.attempt(&reported.id).await;
    f.agents
        .mark_cut_off(|id| {
            Ok(if id == reported.id {
                vec![reported_attempt.clone()]
            } else {
                vec![]
            })
        })
        .unwrap();
    let f = Arc::new(f.reopen());
    let before = f.attempt(&cut.id).await;
    let pending = {
        let f = Arc::clone(&f);
        let id = cut.id.clone();
        let door = door.clone();
        tokio::spawn(async move {
            f.agents
                .call(&agent_ctx(&f, &door), "agent.resume", json!({"id": id}))
                .await
        })
    };
    f.until_attempt_changed(&cut.id, &before).await;
    f.session_start(&cut.id, CONVERSATION, "resume")
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(pending.await.unwrap().unwrap()).unwrap();
    assert_eq!(node.id, cut.id);
    assert_ne!(
        node.attempt()
            .as_ref()
            .map(contracts::agent::Ordinal::as_str),
        Some(before.as_str())
    );
}

#[tokio::test]
async fn hm7589a_spawn_without_herdr_core_names_it() {
    let f = Fixture::running("sleep 30");
    let node = exited_with_conversation(&f, CONVERSATION).await;
    let f = f.reopen_without_core();

    let spawned = f.spawn(None, None).await.unwrap_err();
    let resumed = f.resume(&node.id).await.unwrap_err();

    for err in [spawned, resumed] {
        assert!(
            err.message.contains("herdr-core is not installed"),
            "{}",
            err.message
        );
        assert!(
            err.message
                .contains("curl -fsSL https://releases.herdr.dev/core/install.sh | sh"),
            "{}",
            err.message
        );
    }
}

#[tokio::test]
async fn u11619a_resume_of_a_removed_agent_changes_nothing() {
    let f = Fixture::running("sleep 30");
    let node = f.spawn(None, None).await.unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    f.call("rail.remove", json!({"id": node.id})).await.unwrap();
    let before = f.tree().await;

    let err = f.resume(&node.id).await.unwrap_err();

    assert_eq!(err.code, code::NOT_FOUND);
    assert_eq!(f.tree().await, before);
    assert!(f.tree().await.is_empty());
}
