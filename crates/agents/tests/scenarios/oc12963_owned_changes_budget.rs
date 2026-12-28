use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::json;

use crate::common::Fixture;
use crate::u7853a_group_read::{git, write, wrote};

fn slow_git(dir: &std::path::Path, seconds: u32, every: bool) -> agents::worktree::Git {
    let slept = dir.join("slept");
    let once = if every {
        String::new()
    } else {
        format!("[ -e '{0}' ] && break; : > '{0}'; ", slept.display())
    };
    crate::worktrees::wrapped_git(
        dir,
        &format!(
            "case \"$PWD $*\" in *slowrepo*) while :; do {once}sleep {seconds}; break; done;; esac\nexec \"$REAL\" \"$@\""
        ),
    )
}

async fn fixture(
    wrapper: &std::path::Path,
    seconds: u32,
    every: bool,
    planning: u64,
) -> (Fixture, std::path::PathBuf) {
    let git_double = slow_git(wrapper, seconds, every)
        .with_bound(Duration::from_secs(1))
        .with_spawn_bounds(
            Duration::from_secs(planning),
            Duration::from_secs(planning + 3),
        );
    let f = Fixture::in_git_project("sleep 30", git_double);
    let project = std::fs::canonicalize(f.dir.path()).unwrap();
    write(&project, "seed.txt", "a\n");
    git(&project, &["config", "user.email", "t@t"]);
    git(&project, &["config", "user.name", "t"]);
    git(&project, &["add", "-A"]);
    git(&project, &["commit", "-q", "-m", "seed"]);
    (f, project)
}

async fn agent_editing(f: &Fixture, project: &std::path::Path, name: &str) -> String {
    let node = f.spawn(None, None).await.unwrap();
    let path = write(project, name, "x\n");
    wrote(f, &node.base.id, &path).await;
    node.base.id
}

#[tokio::test]
async fn oc12963a_a_slow_git_inside_the_spawn_bound_still_lists_the_changes() {
    let wrapper = tempfile::tempdir().unwrap();
    let (f, project) = fixture(wrapper.path(), 2, true, 20).await;
    let id = slow_agent(&f, &project).await;

    let owned = f
        .call("agent.ownedChanges", json!({"id": id}))
        .await
        .unwrap();

    assert_eq!(owned["groups"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn oc12963a_git_past_the_spawn_bound_fails_the_read_cleanly() {
    let wrapper = tempfile::tempdir().unwrap();
    let (f, project) = fixture(wrapper.path(), 4, true, 2).await;
    let id = slow_agent(&f, &project).await;

    let err = f
        .call("agent.ownedChanges", json!({"id": id}))
        .await
        .unwrap_err();

    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
    let running = std::process::Command::new("pgrep")
        .arg("-f")
        .arg(wrapper.path().join("git").to_string_lossy().as_ref())
        .status()
        .unwrap();
    assert!(!running.success(), "a Git process is still running");
}

#[tokio::test]
async fn oc12963b_a_slow_read_leaves_the_other_reads_whole() {
    let wrapper = tempfile::tempdir().unwrap();
    let (f, project) = fixture(wrapper.path(), 1, true, 20).await;
    let f = Arc::new(f);
    let slow = slow_agent(&f, &project).await;
    let mut others = Vec::new();
    for n in 0..11 {
        others.push(agent_editing(&f, &project, &format!("quick{n}.txt")).await);
    }
    let started = Instant::now();
    let slow_read = {
        let f = Arc::clone(&f);
        tokio::spawn(async move { f.call("agent.ownedChanges", json!({"id": slow})).await })
    };
    let mut reads = Vec::new();
    for id in others {
        let f = Arc::clone(&f);
        reads.push(tokio::spawn(async move {
            let owned = f.call("agent.ownedChanges", json!({"id": id})).await;
            (owned, started.elapsed())
        }));
    }

    for read in reads {
        let (owned, took) = read.await.unwrap();
        assert!(!owned.unwrap()["groups"].as_array().unwrap().is_empty());
        assert!(took < Duration::from_secs(1), "{took:?}");
    }
    assert!(slow_read.await.unwrap().is_ok());
}

async fn slow_agent(f: &Fixture, project: &std::path::Path) -> String {
    let repo = project.join("slowrepo");
    std::fs::create_dir_all(&repo).unwrap();
    git(&repo, &["init", "-q", "-b", "main"]);
    write(&repo, "seed.txt", "a\n");
    git(&repo, &["config", "user.email", "t@t"]);
    git(&repo, &["config", "user.name", "t"]);
    git(&repo, &["add", "-A"]);
    git(&repo, &["commit", "-q", "-m", "seed"]);
    agent_editing(f, &repo, "edit.txt").await
}
