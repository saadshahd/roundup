use std::sync::Arc;
use std::time::Duration;

use agents::{IDLE_END_AFTER, IdleWatch};
use contracts::agent::EndedBy;
use rpc::RpcError;
use serde_json::json;
use tokio::time::Instant;

use crate::a8473e::end_of;
use crate::common::{Fixture, until_file};
use crate::ise8838::idle_job;
use crate::resume::CONVERSATION;

const LINE: &str = "the user did not interrupt you. Go on with your order.";
const PROGRAM: &str =
    "echo $$ > pid; echo \"$@\" > argv.txt; trap 'exit 0' USR1; while :; do sleep 0.2; done";

fn signal(sig: &str, pid: &str) {
    std::process::Command::new("kill")
        .args([sig, pid])
        .status()
        .unwrap();
}

async fn ended_by(f: &mut Fixture, by: EndedBy) -> String {
    if by == EndedBy::Idle {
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
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    match by {
        EndedBy::AppQuit | EndedBy::DaemonRestart => {
            f.agents.note_shutdown(by);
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

async fn resumed_argv(f: Fixture, id: &str) -> String {
    let argv = f.dir.path().join("argv.txt");
    std::fs::remove_file(&argv).ok();
    let f = Arc::new(f);
    let before = f.attempt(id).await;
    let resuming = {
        let (f, id) = (Arc::clone(&f), id.to_owned());
        tokio::spawn(async move { f.call("agent.resume", json!({"id": id})).await })
    };
    f.until_attempt_changed(id, &before).await;
    f.session_start(id, CONVERSATION, "resume").await.unwrap();
    resuming.await.unwrap().unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    for _ in 0..500 {
        let text = std::fs::read_to_string(&argv).unwrap_or_default();
        if text.ends_with('\n') {
            return text;
        }
        tick.tick().await;
    }
    panic!("no launch ever resumed");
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
        let argv = resumed_argv(f, &id).await;
        assert_eq!(argv.contains(LINE), told, "{by:?}: {argv}");
    }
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
