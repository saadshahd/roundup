use std::sync::Arc;
use std::time::Duration;

use contracts::agent::RailNode;
use serde_json::{Value, json};

use crate::common::Fixture;

const CONVERSATION: &str = "11111111-1111-1111-1111-111111111111";

fn slow_listing_git(dir: &std::path::Path, seconds: u32) -> agents::worktree::Git {
    let armed = dir.join("armed");
    crate::worktrees::wrapped_git(
        dir,
        &format!(
            "if [ \"$1\" = worktree ] && [ \"$2\" = list ] && [ -e '{}' ]; then sleep {seconds}; fi\nexec \"$REAL\" \"$@\"",
            armed.display()
        ),
    )
}

async fn ended_in_a_worktree(f: &Fixture, armed: &std::path::Path) -> RailNode {
    crate::worktrees::set_worktrees(f, true, None).await;
    let spawned = f
        .call(
            "agent.spawn",
            json!({"cwd": f.dir.path().to_string_lossy(), "prompt": Value::Null, "parent": Value::Null}),
        )
        .await
        .unwrap();
    let node: RailNode = serde_json::from_value(spawned).unwrap();
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
    std::fs::write(armed, "").unwrap();
    node
}

#[tokio::test]
async fn fp11764b_a_slow_git_inside_the_spawn_bound_still_resumes() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = slow_listing_git(wrapper.path(), 2)
        .with_bound(Duration::from_secs(1))
        .with_spawn_bounds(Duration::from_secs(6), Duration::from_secs(9));
    let f = Arc::new(Fixture::in_git_project("sleep 30", git));
    let node = ended_in_a_worktree(&f, &wrapper.path().join("armed")).await;
    let old_attempt = node.attempt().unwrap();
    let resuming = {
        let f = Arc::clone(&f);
        let id = node.id.clone();
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&node.id, &old_attempt).await;
    f.session_start(&node.id, CONVERSATION, "resume")
        .await
        .unwrap();

    let resumed = resuming.await.unwrap().unwrap();

    assert!(resumed.terminal_id().is_some());
}

#[tokio::test]
async fn fp11764b_git_past_the_spawn_bound_fails_the_resume_cleanly() {
    let wrapper = tempfile::tempdir().unwrap();
    let git = slow_listing_git(wrapper.path(), 3)
        .with_bound(Duration::from_secs(1))
        .with_spawn_bounds(Duration::from_secs(2), Duration::from_secs(4));
    let f = Fixture::in_git_project("sleep 30", git);
    let node = ended_in_a_worktree(&f, &wrapper.path().join("armed")).await;
    let before = crate::worktrees::git_state(f.dir.path());

    let err = f.resume(&node.id).await.unwrap_err();

    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
    let after = f.tree().await;
    assert_eq!(after.len(), 1);
    assert!(after[0].worktree().is_some());
    assert!(after[0].terminal_id().is_none());
    assert_eq!(crate::worktrees::git_state(f.dir.path()), before);
    assert!(f.can_resume(&after, &node.id), "conversation unchanged");
    let wrapper_git = wrapper.path().join("git");
    let running = std::process::Command::new("pgrep")
        .arg("-f")
        .arg(wrapper_git.to_string_lossy().as_ref())
        .status()
        .unwrap();
    assert!(!running.success(), "a Git process is still running");
}
