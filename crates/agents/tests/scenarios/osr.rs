use std::sync::Arc;

use agents::{IDLE_END_AFTER, IdleWatch};
use contracts::Kind;
use contracts::agent::EndedBy;
use rpc::RpcError;
use serde_json::json;
use tokio::time::Instant;

use crate::a8473e::end_of;
use crate::common::{Fixture, star, status_of, until_file};
use crate::ise8838::idle_job;
use crate::resume::CONVERSATION;

/// The line each end by roundup adds; `""` after any other end.
fn line(by: EndedBy) -> &'static str {
    match by {
        EndedBy::AppQuit | EndedBy::DaemonRestart => {
            "roundup quit and ended your last turn; the user did not interrupt you. Go on with your order."
        }
        EndedBy::Guard => {
            "roundup stopped your program and ended your last turn; the user did not interrupt you. Go on with your order."
        }
        EndedBy::Idle => {
            "roundup slept your idle program; the user did not interrupt you. Go on with your order."
        }
        EndedBy::UserStop | EndedBy::AgentExit | EndedBy::HostDied => "",
    }
}

/// Whether `notes` carry any end's line: all of them say the user did not interrupt.
fn told_in(notes: &str) -> bool {
    notes.contains("the user did not interrupt you")
}

const PROGRAM: &str = "echo $$ > pid; echo \"$@\" > argv.txt; stty raw -echo; \
     trap 'exit 0' USR1; until [ -e star ]; do sleep 0.02; done; \
     printf '\\033]0;\\342\\234\\263 Claude Code\\007'; \
     exec 3<&0; cat >> typed <&3 & while :; do sleep 0.2; done";

fn signal(sig: &str, pid: &str) {
    std::process::Command::new("kill")
        .args([sig, pid])
        .status()
        .unwrap();
}

async fn ended_by(f: &mut Fixture, by: EndedBy) -> String {
    if by == EndedBy::Idle {
        star(f.dir.path());
        let (id, _) = idle_job(f, "job").await;
        let attempt = f.attempt(&id).await;
        let reported = move |_: &str| Ok::<_, RpcError>(vec![attempt.clone()]);
        let (mut watch, t0) = (IdleWatch::default(), Instant::now());
        f.agents
            .end_idle_jobs(&mut watch, t0, &reported)
            .await
            .unwrap();
        f.agents
            .end_idle_jobs(&mut watch, t0 + IDLE_END_AFTER, &reported)
            .await
            .unwrap();
        end_of(f, &id).await;
        return id;
    }
    let id = f.spawn(None, None).await.unwrap().id.clone();
    let pid = until_file(&f.dir.path().join("pid"))
        .await
        .trim()
        .to_owned();
    star(f.dir.path());
    f.until(|tree| status_of(tree, &id).kind == Kind::Idle)
        .await;
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    match by {
        EndedBy::AppQuit | EndedBy::DaemonRestart => {
            crate::steer::signal(f, &id, "UserPromptSubmit").await;
            let spare = f.agents.note_shutdown(by).await;
            assert!(spare.is_empty(), "SAC2 spares only a waiting Agent");
            signal("-9", &pid);
        }
        EndedBy::Guard => {
            f.agents.note_guard_end(&id);
            signal("-9", &pid);
        }
        EndedBy::UserStop => {
            f.call("agent.stop", json!({"id": id})).await.unwrap();
        }
        EndedBy::AgentExit => signal("-USR1", &pid),
        EndedBy::HostDied => signal("-9", &pid),
        EndedBy::Idle => unreachable!(),
    }
    end_of(f, &id).await;
    id
}

async fn resumed_notes(f: Fixture, id: &str, told: bool) -> String {
    let seen = f.inbox().len();
    let f = Arc::new(f);
    let before = f.attempt(id).await;
    let resuming = {
        let (f, id) = (Arc::clone(&f), id.to_owned());
        tokio::spawn(async move { f.call("agent.resume", json!({"id": id})).await })
    };
    f.until_attempt_changed(id, &before).await;
    f.session_start(id, CONVERSATION, "resume").await.unwrap();
    if told {
        f.until_inbox(seen + 1).await;
        crate::steer::signal(&f, id, "UserPromptSubmit").await;
    }
    resuming.await.unwrap().unwrap();
    f.inbox()
        .split_off(seen)
        .into_iter()
        .map(|(_, body)| body)
        .collect()
}

#[tokio::test]
async fn osr1_a_resume_after_a_roundup_stop_tells_the_agent_to_go_on() {
    for (by, told) in [
        (EndedBy::AppQuit, true),
        (EndedBy::DaemonRestart, true),
        (EndedBy::Guard, true),
        (EndedBy::Idle, true),
        (EndedBy::UserStop, false),
        (EndedBy::AgentExit, false),
        (EndedBy::HostDied, false),
    ] {
        let mut f = Fixture::running(PROGRAM);
        let id = ended_by(&mut f, by).await;
        let notes = resumed_notes(f, &id, told).await;
        assert_eq!(told_in(&notes), told, "{by:?}: {notes}");
        assert!(notes.contains(line(by)), "{by:?}: {notes}");
    }
}

#[tokio::test]
async fn osr4_a_resume_after_a_daemon_restart_still_tells_the_agent_to_go_on() {
    told_after_reopen([
        (EndedBy::AppQuit, true),
        (EndedBy::DaemonRestart, true),
        (EndedBy::Guard, true),
        (EndedBy::Idle, true),
    ])
    .await;
}

#[tokio::test]
async fn osr4_a_resume_after_a_daemon_restart_tells_nothing_after_another_end() {
    told_after_reopen([
        (EndedBy::UserStop, false),
        (EndedBy::AgentExit, false),
        (EndedBy::HostDied, false),
    ])
    .await;
}

async fn told_after_reopen<const N: usize>(ends: [(EndedBy, bool); N]) {
    for (by, told) in ends {
        let mut f = Fixture::running(PROGRAM);
        let id = ended_by(&mut f, by).await;
        let f = f.reopen();
        let notes = resumed_notes(f, &id, told).await;
        assert_eq!(told_in(&notes), told, "{by:?}: {notes}");
        assert!(notes.contains(line(by)), "{by:?}: {notes}");
    }
}

#[tokio::test]
async fn osr4_a_stale_attempts_end_tells_nothing_after_a_daemon_restart() {
    let mut f = Fixture::running(PROGRAM);
    let id = ended_by(&mut f, EndedBy::AppQuit).await;
    let before = f.attempt(&id).await;
    let f = Arc::new(f);
    let resuming = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.call("agent.resume", json!({"id": id})).await })
    };
    f.until_attempt_changed(&id, &before).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    f.until_inbox(1).await;
    crate::steer::signal(&f, &id, "UserPromptSubmit").await;
    resuming.await.unwrap().unwrap();
    let f = Arc::into_inner(f).unwrap().reopen();
    let notes = resumed_notes(f, &id, false).await;
    assert!(!told_in(&notes), "stale Attempt's end: {notes}");
}

#[tokio::test]
async fn raq1_a_door_cut_off_mid_turn_is_ready_for_the_line_once_its_session_starts() {
    let mut f = Fixture::running("echo $$ > \"$(dirname \"$0\")/pid\"; exec sleep 30");
    let door = f.workstream("team", None).await;
    f.call("rail.startDoor", json!({"id": door})).await.unwrap();
    let pid = until_file(&f.dir.path().join("pid")).await;
    f.session_start(&door, CONVERSATION, "startup")
        .await
        .unwrap();
    crate::steer::signal(&f, &door, "UserPromptSubmit").await;
    f.agents.note_shutdown(EndedBy::AppQuit).await;
    signal("-9", pid.trim());
    end_of(&mut f, &door).await;

    let before = f.attempt(&door).await;
    let f = Arc::new(f);
    let starting = {
        let (f, id) = (Arc::clone(&f), door.clone());
        tokio::spawn(async move { crate::resume::door::start_door(&f, &id).await })
    };
    f.until_attempt_changed(&door, &before).await;
    f.session_start(&door, CONVERSATION, "resume")
        .await
        .unwrap();
    starting.await.unwrap().unwrap();

    let sent = f.until_inbox(1).await;
    assert!(sent[0].1.starts_with(line(EndedBy::AppQuit)), "{sent:?}");
    let tree = f.tree().await;
    assert_eq!(
        crate::common::status_of(&tree, &door).kind,
        contracts::Kind::Idle,
        "Messages are held while the Door reads as starting"
    );
    let read = f.agents.status_of(&door).await.unwrap();
    assert_eq!(
        (read.kind, read.finished.as_str()),
        (contracts::Kind::Working, "0"),
        "B56a: no reader of a finish sees one before the first turn"
    );
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = std::process::Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

#[test]
fn osr2_a_new_branch_starts_at_the_base_whatever_the_checkout_holds() {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path().canonicalize().unwrap();
    crate::common::init_repo(&project);
    let base = git(&project, &["rev-parse", "main"]);
    for work in ["a", "c"] {
        git(&project, &["checkout", "-q", "-b", work, "main"]);
        git(&project, &["commit", "-q", "--allow-empty", "-m", work]);
    }
    let planner = agents::worktree::Git::with_path(std::env::var("PATH").unwrap());
    for held in ["a", "c"] {
        git(&project, &["checkout", "-q", held]);
        let head = git(&project, &["rev-parse", "HEAD"]);
        let plan = planner.plan_on(&project, "1", Some("b")).unwrap();
        assert_ne!(plan.commit, head, "checkout on {held}");
        assert_eq!(plan.commit, base, "checkout on {held}");
        assert_eq!(git(&project, &["rev-parse", "HEAD"]), head);
    }
}

#[tokio::test]
async fn osr3_the_spawn_result_says_created_or_adopted() {
    let f = Fixture::in_git_project("sleep 30", agents::worktree::Git::from_env());
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let spawn = |branch: &'static str| {
        let (f, cwd) = (&f, cwd.clone());
        async move {
            let node = f
                .call(
                    "agent.spawn",
                    json!({"cwd": cwd, "worktree": {"branch": branch}}),
                )
                .await
                .unwrap();
            serde_json::from_value::<contracts::agent::RailNode>(node).unwrap()
        }
    };
    let created = spawn("shared").await.worktree().unwrap();
    let adopted = spawn("shared").await.worktree().unwrap();

    assert!(!created.adopted);
    assert!(adopted.adopted);
    assert_eq!(adopted.path, created.path);
}
