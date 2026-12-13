use std::path::Path;
use std::sync::Arc;

use agents::worktree::Git;
use contracts::agent::RailNode;
use serde_json::json;

use crate::common::Fixture;
use crate::resume::CONVERSATION;

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8_lossy(&output.stdout).into_owned()
}

async fn resumed(f: Fixture, node: &RailNode) -> (Arc<Fixture>, Result<RailNode, rpc::RpcError>) {
    let f = Arc::new(f);
    let old = node.attempt().unwrap();
    let id = node.id.clone();
    let resuming = {
        let (f, id) = (Arc::clone(&f), id.clone());
        tokio::spawn(async move { f.resume(&id).await })
    };
    f.until_attempt_changed(&id, &old).await;
    f.session_start(&id, CONVERSATION, "resume").await.unwrap();
    (f, resuming.await.unwrap())
}

async fn ended(f: &Fixture, node: &RailNode) {
    f.session_start(&node.id, CONVERSATION, "startup")
        .await
        .unwrap();
    f.call("agent.stop", json!({"id": node.id})).await.unwrap();
}

#[tokio::test]
async fn rb8811_resume_follows_the_folders_branch() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    f.call("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let node = f.spawn(None, None).await.unwrap();
    let before = node.worktree().unwrap();
    ended(&f, &node).await;
    let folder = Path::new(&before.path);
    git(folder, &["switch", "-q", "-c", "other"]);
    let refs = git(f.dir.path(), &["for-each-ref"]);

    let (f, reply) = resumed(f, &node).await;
    let reply = reply.unwrap();

    let after = reply.worktree().unwrap();
    assert_eq!(after.branch, "other");
    assert_eq!((&after.path, &after.base), (&before.path, &before.base));
    let terminal = reply.terminal_id().unwrap();
    let cwd = f
        .terminals
        .list()
        .await
        .into_iter()
        .find(|t| t.id == terminal)
        .unwrap()
        .cwd;
    assert_eq!(cwd.trim_end_matches('/'), before.path);
    assert_eq!(git(f.dir.path(), &["for-each-ref"]), refs);

    let f = Arc::into_inner(f).unwrap().reopen();
    let row = f
        .tree()
        .await
        .into_iter()
        .find(|n| n.id == node.id)
        .unwrap();
    assert_eq!(row.worktree().unwrap().branch, "other");
}

async fn adopted(f: &Fixture, home: &Path) -> (RailNode, std::path::PathBuf) {
    let folder = home.join("mine");
    git(
        f.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "mine",
            folder.to_str().unwrap(),
        ],
    );
    let node: RailNode = serde_json::from_value(
        f.call(
            "agent.adopt",
            json!({"path": folder.to_string_lossy(), "branch": "mine"}),
        )
        .await
        .unwrap(),
    )
    .unwrap();
    ended(f, &node).await;
    (node, folder)
}

#[tokio::test]
async fn af8717i_an_adopted_folder_on_another_branch_resumes_as_it_is() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let home = tempfile::tempdir().unwrap();
    let (node, folder) = adopted(&f, home.path()).await;
    git(&folder, &["switch", "-q", "-c", "other"]);
    let refs = git(f.dir.path(), &["for-each-ref"]);
    let listed = git(f.dir.path(), &["worktree", "list", "--porcelain"]);

    let (f, reply) = resumed(f, &node).await;

    assert_eq!(reply.unwrap().worktree().unwrap().branch, "other");
    assert_eq!(git(f.dir.path(), &["for-each-ref"]), refs);
    assert_eq!(
        git(f.dir.path(), &["worktree", "list", "--porcelain"]),
        listed
    );
}

#[tokio::test]
async fn af8717k_resume_of_a_gone_adopted_folder_names_remove() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let home = tempfile::tempdir().unwrap();
    let (node, folder) = adopted(&f, home.path()).await;
    std::fs::remove_dir_all(&folder).unwrap();

    let err = f.resume(&node.id).await.unwrap_err();

    assert_eq!(err.code, rpc::code::NOT_FOUND);
    assert!(err.message.starts_with("worktree_gone"), "{}", err.message);
    assert!(!folder.exists(), "an adopted folder is never made again");
}
