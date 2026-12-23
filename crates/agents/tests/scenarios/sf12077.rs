use std::path::{Path, PathBuf};
use std::time::Duration;

use agents::worktree::Git;
use contracts::agent::RailNode;
use serde_json::json;

use crate::a8473e::end_of;
use crate::common::{Fixture, until_file, until_holds};

const CLAUDE: &str = "G=$(git rev-parse --path-format=absolute --git-common-dir)\n\
    echo $$ >> \"$G/pids\"\nsleep 30";

async fn signalled(f: &mut Fixture, node: &RailNode, nth: usize) {
    let pids = f.dir.path().join(".git/pids");
    until_file(&pids).await;
    until_holds("the nth pid is recorded", || {
        std::fs::read_to_string(&pids).is_ok_and(|body| body.lines().nth(nth).is_some())
    })
    .await;
    let pid = std::fs::read_to_string(&pids)
        .unwrap()
        .lines()
        .nth(nth)
        .unwrap()
        .to_owned();
    std::process::Command::new("kill")
        .args(["-TERM", pid.trim()])
        .status()
        .unwrap();
    end_of(f, &node.id).await;
    settle().await;
}

async fn spawn_on(f: &Fixture, branch: &str) -> RailNode {
    let cwd = f.dir.path().to_string_lossy().into_owned();
    let params = json!({"cwd": cwd, "worktree": {"branch": branch}});
    serde_json::from_value(f.call("agent.spawn", params).await.unwrap()).unwrap()
}

fn git(dir: &Path, args: &[&str]) -> String {
    let output = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .unwrap();
    assert!(output.status.success(), "git {args:?}");
    String::from_utf8_lossy(&output.stdout).into_owned()
}

async fn creator_and_adopter() -> (Fixture, RailNode, RailNode, PathBuf) {
    let f = Fixture::in_git_project(CLAUDE, Git::from_env());
    let a = spawn_on(&f, "shared").await;
    let b = spawn_on(&f, "shared").await;
    assert!(!a.worktree().unwrap().adopted);
    assert!(b.worktree().unwrap().adopted);
    let folder = PathBuf::from(&a.worktree().unwrap().path);
    std::fs::write(folder.join("untracked"), "mine\n").unwrap();
    (f, a, b, folder)
}

fn assert_kept(f: &Fixture, folder: &Path) {
    assert_eq!(
        std::fs::read_to_string(folder.join("untracked")).unwrap(),
        "mine\n"
    );
    assert!(git(f.dir.path(), &["for-each-ref", "refs/roundup/saved"]).is_empty());
    assert!(git(f.dir.path(), &["worktree", "list"]).contains(folder.to_str().unwrap()));
    assert!(git(f.dir.path(), &["for-each-ref", "refs/heads"]).contains("refs/heads/shared"));
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(1500)).await;
}

#[tokio::test]
async fn sf12077a_the_creator_ending_keeps_the_folder_a_live_adopter_uses() {
    let (mut f, a, b, folder) = creator_and_adopter().await;

    signalled(&mut f, &a, 0).await;
    assert_kept(&f, &folder);

    signalled(&mut f, &b, 1).await;
    assert!(!folder.exists());
    assert!(!git(f.dir.path(), &["for-each-ref", "refs/roundup/saved"]).is_empty());
}

#[tokio::test]
async fn sf12077a_a_lost_creator_keeps_the_folder_a_live_adopter_uses() {
    let (f, _a, _b, folder) = creator_and_adopter().await;
    until_file(&f.dir.path().join(".git/pids")).await;
    let pid = std::fs::read_to_string(f.dir.path().join(".git/pids")).unwrap();
    std::process::Command::new("kill")
        .args(["-KILL", pid.lines().next().unwrap()])
        .status()
        .unwrap();
    let f = f.reopen_over_core();
    settle().await;

    assert_kept(&f, &folder);
}

#[tokio::test]
async fn sf12077a_removing_the_creator_row_keeps_the_folder_a_live_adopter_uses() {
    let (f, a, _b, folder) = creator_and_adopter().await;

    f.call("rail.remove", json!({"id": a.id})).await.unwrap();
    settle().await;

    assert_kept(&f, &folder);
}
