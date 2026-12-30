use std::sync::mpsc;
use std::time::Duration;

use serde_json::json;

use crate::common::Fixture;
use crate::u7853a_group_read::{git, write, wrote};

#[tokio::test]
async fn oc13154b_owned_changes_replies_inside_the_call_bound_when_the_git_lane_is_full() {
    let f = Fixture::in_git_project("sleep 30", agents::worktree::Git::from_env());
    let project = std::fs::canonicalize(f.dir.path()).unwrap();
    write(&project, "seed.txt", "a\n");
    git(&project, &["config", "user.email", "t@t"]);
    git(&project, &["config", "user.name", "t"]);
    git(&project, &["add", "-A"]);
    git(&project, &["commit", "-q", "-m", "seed"]);
    let node = f.spawn(None, None).await.unwrap();
    let path = write(&project, "edit.txt", "x\n");
    wrote(&f, &node.base.id, &path).await;

    let (release, held) = mpsc::channel::<()>();
    let held = std::sync::Arc::new(std::sync::Mutex::new(held));
    let mut holders = Vec::new();
    for _ in 0..agents::lane::GIT_READS {
        let held = std::sync::Arc::clone(&held);
        holders.push(tokio::spawn(agents::lane::git().joined(move || {
            let _ = held.lock().unwrap().recv();
        })));
    }
    tokio::time::sleep(Duration::from_millis(50)).await;
    tokio::time::pause();

    let f = std::sync::Arc::new(f);
    let read = {
        let (f, id) = (std::sync::Arc::clone(&f), node.base.id.clone());
        tokio::spawn(async move { f.call("agent.ownedChanges", json!({"id": id})).await })
    };
    for _ in 0..300 {
        std::thread::sleep(Duration::from_millis(10));
        tokio::task::yield_now().await;
        if read.is_finished() {
            break;
        }
        tokio::time::advance(Duration::from_secs(1)).await;
    }
    assert!(read.is_finished(), "the read is still unanswered");
    let err = read.await.unwrap().unwrap_err();

    assert!(
        err.message.starts_with("worktree_failed"),
        "{}",
        err.message
    );
    assert!(err.message.contains("git lane was busy"), "{}", err.message);

    drop(release);
    for holder in holders {
        holder.await.unwrap().unwrap();
    }
    let owned = f
        .call("agent.ownedChanges", json!({"id": node.base.id}))
        .await
        .unwrap();
    assert_eq!(owned["groups"].as_array().unwrap().len(), 1);
}
