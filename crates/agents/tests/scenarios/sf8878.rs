use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use agents::worktree::Git;
use contracts::agent::RailNode;
use serde_json::json;

use crate::a8473e::end_of;
use crate::common::{Fixture, until_file, until_holds};
use crate::resume::CONVERSATION;

const CLAUDE: &str = "G=$(git rev-parse --path-format=absolute --git-common-dir)\n\
    echo $$ > \"$G/pid-$(basename \"$PWD\")\"\nsleep 30";

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

fn folder_of(node: &RailNode) -> PathBuf {
    node.worktree().unwrap().path.clone().into()
}

async fn sharing() -> (Fixture, RailNode, RailNode, PathBuf) {
    let f = Fixture::in_git_project(CLAUDE, Git::from_env());
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let a = f.spawn(None, None).await.unwrap();
    let b = f.spawn(None, None).await.unwrap();
    f.session_start(&a.id, CONVERSATION, "startup")
        .await
        .unwrap();
    let (folder, branch) = (folder_of(&a), a.worktree().unwrap().branch.clone());
    std::fs::write(folder.join("untracked"), "mine\n").unwrap();
    let db = rusqlite::Connection::open(f.dir.path().join(".roundup/agents.db")).unwrap();
    db.execute(
        "UPDATE nodes SET worktree_path=?1, worktree_branch=?2 WHERE id=?3",
        rusqlite::params![folder.to_str().unwrap(), branch, b.id],
    )
    .unwrap();
    (f, a, b, folder)
}

async fn signalled(f: &mut Fixture, a: &RailNode, common: &Path) {
    let pid_file = common.join(format!(
        "pid-{}",
        folder_of(a).file_name().unwrap().to_string_lossy()
    ));
    let pid = until_file(&pid_file).await;
    std::process::Command::new("kill")
        .args(["-TERM", pid.trim()])
        .status()
        .unwrap();
    end_of(f, &a.id).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
}

#[tokio::test]
async fn sf8878a_an_outside_signal_end_keeps_a_shared_folder() {
    let (mut f, a, _b, folder) = sharing().await;
    let common = f.dir.path().join(".git");
    signalled(&mut f, &a, &common).await;

    assert_eq!(
        std::fs::read_to_string(folder.join("untracked")).unwrap(),
        "mine\n"
    );
    assert!(git(f.dir.path(), &["for-each-ref", "refs/roundup/saved"]).is_empty());
    assert!(git(f.dir.path(), &["worktree", "list"]).contains(folder.to_str().unwrap()));
}

#[tokio::test]
async fn sf8878c_a_signalled_exit_and_resume_keep_the_second_agents_files() {
    let (mut f, a, _b, folder) = sharing().await;
    let common = f.dir.path().join(".git");
    let inode = std::fs::metadata(&folder).unwrap().ino();
    signalled(&mut f, &a, &common).await;

    let resumed = tokio::time::timeout(Duration::from_secs(20), async {
        let old = a.attempt().unwrap();
        let resuming = f.resume(&a.id);
        let acked = async {
            f.until_attempt_changed(&a.id, &old).await;
            f.session_start(&a.id, CONVERSATION, "resume").await
        };
        let (reply, _) = tokio::join!(resuming, acked);
        reply
    })
    .await
    .unwrap();

    assert_eq!(
        std::fs::read_to_string(folder.join("untracked")).unwrap(),
        "mine\n"
    );
    assert_eq!(std::fs::metadata(&folder).unwrap().ino(), inode);
    if let Ok(node) = resumed {
        assert_eq!(folder_of(&node), folder);
    }
    assert!(git(f.dir.path(), &["worktree", "list"]).contains(folder.to_str().unwrap()));
}

#[tokio::test]
async fn sf8922a_a_deferred_removal_leaves_a_folder_taken_after_the_last_refresh() {
    let (f, a, _b, folder) = sharing().await;

    let db = rusqlite::Connection::open(f.dir.path().join(".roundup/agents.db")).unwrap();
    db.execute_batch(include_str!(
        "../../../storage/migrations/project/0027-rail-deletions.sql"
    ))
    .unwrap();
    db.execute_batch(
        "CREATE TABLE deliverable_project (id TEXT); INSERT INTO deliverable_project VALUES ('p');",
    )
    .unwrap();
    drop(db);
    let (_, _, mut deferred) = f
        .agents
        .remove_deferred_with(
            contracts::Actor::user(),
            vec![a.id.clone()],
            "remove",
            |_, _| Ok(()),
        )
        .await
        .unwrap();
    deferred.finish().await.unwrap();

    assert_eq!(
        std::fs::read_to_string(folder.join("untracked")).unwrap(),
        "mine\n"
    );
    assert!(git(f.dir.path(), &["for-each-ref", "refs/roundup/saved"]).is_empty());
}

async fn adopter_ends_after_creator_removed(restart: bool) {
    let script = "G=$(git rev-parse --path-format=absolute --git-common-dir)\n\
        while [ ! -e \"$G/end\" ]; do sleep 0.1; done";
    let mut f = Fixture::in_git_project(script, Git::from_env());
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let mut spawned = Vec::new();
    for _ in 0..2 {
        let node = f
            .call(
                "agent.spawn",
                json!({"cwd": cwd, "worktree": {"branch": "shared"}}),
            )
            .await
            .unwrap();
        spawned.push(serde_json::from_value::<RailNode>(node).unwrap());
    }
    let (a, b) = (&spawned[0], &spawned[1]);
    let folder = folder_of(a);
    assert!(b.worktree().unwrap().adopted);

    f.call("rail.remove", json!({"id": a.id})).await.unwrap();
    assert!(folder.exists());
    assert!(git(f.dir.path(), &["for-each-ref", "refs/heads/shared"]).contains("shared"));

    if restart {
        f = f.reopen_over_core();
    }
    std::fs::write(f.dir.path().join(".git/end"), "").unwrap();
    end_of(&mut f, &b.id).await;
    until_holds("the adopter's folder is released", || !folder.exists()).await;
    until_holds("the creator's branch is deleted", || {
        !git(f.dir.path(), &["for-each-ref", "refs/heads"]).contains("refs/heads/shared")
    })
    .await;

    assert!(!git(f.dir.path(), &["worktree", "list"]).contains(folder.to_str().unwrap()));
    assert!(!git(f.dir.path(), &["for-each-ref", "refs/heads"]).contains("refs/heads/shared"));
    assert!(git(f.dir.path(), &["for-each-ref", "refs/roundup/saved"]).is_empty());
}

#[tokio::test]
async fn sf12141a_the_adopter_ending_releases_the_folder_after_the_creator_row_is_removed() {
    adopter_ends_after_creator_removed(false).await;
}

#[tokio::test]
async fn sf12141a_the_adopter_ending_after_a_restart_releases_the_folder() {
    adopter_ends_after_creator_removed(true).await;
}
