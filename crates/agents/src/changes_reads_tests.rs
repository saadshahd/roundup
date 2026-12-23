use std::os::unix::fs::PermissionsExt;
use std::sync::Arc;
use std::time::{Duration, Instant};

use rpc::Bus;
use terminal::Terminals;

use crate::agent::Runs;
use crate::store::tests::{running_agent, shared_over_temp_dir};
use crate::{Agents, Launcher, Observation, worktree};

fn slow_git(
    seconds: &str,
    repo: &std::path::Path,
) -> (tempfile::TempDir, std::path::PathBuf, worktree::Git) {
    let real = String::from_utf8(
        rpc::busy::command("sh")
            .args(["-c", "command -v git"])
            .output()
            .unwrap()
            .stdout,
    )
    .unwrap();
    std::fs::write(repo.join("edited.rs"), "fn main() {}\n").unwrap();
    for args in [
        vec!["init", "-q", "-b", "main"],
        vec!["config", "user.email", "ae@example.com"],
        vec!["config", "user.name", "AE"],
        vec!["add", "."],
        vec!["commit", "-q", "-m", "AE"],
    ] {
        assert!(
            rpc::busy::command("git")
                .args(&args)
                .current_dir(repo)
                .status()
                .unwrap()
                .success()
        );
    }
    std::fs::write(repo.join("edited.rs"), "fn main() { 1; }\n").unwrap();
    let tools = tempfile::tempdir().unwrap();
    let calls = tools.path().join("calls");
    let wrapper = tools.path().join("git");
    std::fs::write(
        &wrapper,
        format!(
            "#!/bin/sh\necho \"$@\" >> {}\nsleep {seconds}\nexec {} \"$@\"\n",
            calls.display(),
            real.trim()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&wrapper, std::fs::Permissions::from_mode(0o755)).unwrap();
    let mut path = std::ffi::OsString::from(tools.path());
    path.push(":");
    path.push(std::env::var_os("PATH").unwrap());
    (tools, calls, worktree::Git::with_path(path))
}

fn calls(path: &std::path::Path) -> usize {
    std::fs::read_to_string(path).map_or(0, |text| text.lines().count())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn ln11662b_twenty_owned_changes_reads_share_two_reads_of_git() {
    let dir = tempfile::tempdir().unwrap();
    let (_tools, log, git) = slow_git("0.1", dir.path());
    let bus = Bus::new();
    let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
    let agents = Agents::open_in(
        dir.path(),
        dir.path(),
        bus,
        terminals,
        Launcher::new(
            "claude",
            dir.path().join("claude.json"),
            dir.path().join("rup"),
            None,
        ),
        git,
        crate::Quiet::default().shared(),
    )
    .unwrap();
    let id = running_agent(&agents.shared, None);
    agents
        .shared
        .runs()
        .agent_mut(&id)
        .unwrap()
        .facts
        .record(dir.path().join("edited.rs").display().to_string());

    let agents = Arc::new(agents);
    let mut reads = tokio::task::JoinSet::new();
    for _ in 0..20 {
        let (agents, id) = (Arc::clone(&agents), id.clone());
        reads.spawn(async move { agents.owned_changes(&id).await });
    }
    while let Some(read) = reads.join_next().await {
        assert!(read.unwrap().is_ok());
    }

    assert!(calls(&log) > 0);
    let one_read = {
        let before = calls(&log);
        agents.owned_changes(&id).await.unwrap();
        calls(&log) - before
    };
    assert!(calls(&log) <= 3 * one_read, "{} calls", calls(&log));
}

#[tokio::test(flavor = "current_thread")]
async fn ln11662b_a_slow_git_does_not_hold_another_rpc() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (_tools, _log, git) = slow_git("1", dir.path());
    let shared = crate::store::tests::with_git(shared, git);
    let id = running_agent(&shared, None);
    let payload = serde_json::json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": {"file_path": dir.path().join("edited.rs")},
    });
    let signal = {
        let shared = Arc::clone(&shared);
        tokio::spawn(async move {
            let _ = shared
                .observe_in_lane(
                    contracts::Actor::daemon(),
                    &id,
                    "1",
                    Observation::Signal(payload),
                )
                .await;
        })
    };
    tokio::task::yield_now().await;

    let started = Instant::now();
    tokio::time::sleep(Duration::from_millis(5)).await;

    assert!(started.elapsed() < Duration::from_millis(100));
    assert!(!signal.is_finished());
    drop(dir);
    signal.abort();
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn ln11662b_one_agents_signals_keep_their_order() {
    let (dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let (_tools, _log, git) = slow_git("0.3", dir.path());
    let shared = crate::store::tests::with_git(shared, git);
    let id = running_agent(&shared, None);
    let bash = |event: &str| {
        serde_json::json!({
            "hook_event_name": event,
            "tool_name": "Bash",
            "tool_input": {"command": "touch x"},
        })
    };
    let send = |payload| {
        shared.observe_in_lane(
            contracts::Actor::daemon(),
            &id,
            "1",
            Observation::Signal(payload),
        )
    };

    let (first, second) = tokio::join!(
        send(bash("PreToolUse")),
        send(serde_json::json!({"hook_event_name": "Stop"})),
    );
    first.unwrap();
    second.unwrap();

    let status = shared.runs().agent(&id).map(|agent| match &agent.slot {
        crate::Slot::Running(run) => run.view().status.as_ref().map(|status| status.kind),
        _ => panic!("not running"),
    });
    assert_eq!(status, Some(Some(contracts::Kind::Idle)));
}
