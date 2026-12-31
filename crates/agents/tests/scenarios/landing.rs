use std::path::{Path, PathBuf};

use agents::worktree::Git;
use rpc::code;
use serde_json::{Value, json};

use crate::common::Fixture;
use crate::fetches::Fetches;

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

fn commit_file(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
    git(dir, &["add", name]);
    git(dir, &["commit", "-q", "-m", name]);
}

async fn on(f: &Fixture, check: Option<&str>) -> (String, PathBuf, String) {
    f.call("project.setWorktrees", json!({"on": true, "check": check}))
        .await
        .unwrap();
    let node = f.spawn(None, None).await.unwrap();
    let worktree = node.worktree().expect("a Worktree");
    (node.base.id, worktree.path.into(), worktree.branch)
}

async fn land(f: &Fixture, id: &str) -> Result<Value, rpc::RpcError> {
    f.call("agent.land", json!({"id": id})).await
}

fn snapshot(f: &Fixture, path: &Path, branch: &str) -> [String; 4] {
    [
        git(f.dir.path(), &["rev-parse", "main", branch]),
        git(path, &["status", "--porcelain=v2"]),
        git(f.dir.path(), &["status", "--porcelain=v2"]),
        git(f.dir.path(), &["worktree", "list"]),
    ]
}

fn assert_refused(err: &rpc::RpcError, code: i64, name: &str) {
    assert_eq!(err.code, code, "{}", err.message);
    assert!(
        err.message.starts_with(&format!("{name}: ")),
        "{}",
        err.message
    );
}

#[tokio::test]
async fn g4_a_passing_check_lands_and_the_worktree_is_level() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, Some("true")).await;
    commit_file(&path, "agent.txt", "a");
    commit_file(f.dir.path(), "base.txt", "b");

    let landed = land(&f, &id).await.unwrap();
    let main = git(f.dir.path(), &["rev-parse", "main"]).trim().to_owned();
    assert_eq!(landed, json!({"base": main}));
    assert_eq!(git(&path, &["rev-parse", "HEAD"]).trim(), main);
    assert_eq!(git(f.dir.path(), &["rev-parse", &branch]).trim(), main);
    assert!(f.dir.path().join("agent.txt").exists());
    assert!(f.dir.path().join("base.txt").exists());
    assert_eq!(
        f.call("agent.worktreeState", json!({"id": id}))
            .await
            .unwrap(),
        json!({"ahead": 0, "behind": 0, "dirty": false})
    );
}

#[tokio::test]
async fn g4_refusals_come_in_the_scenarios_order_and_change_nothing() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let plain = f.spawn(None, None).await.unwrap();
    assert_refused(
        &land(&f, &plain.id).await.unwrap_err(),
        code::NOT_FOUND,
        "no_worktree",
    );

    let (id, path, branch) = on(&f, None).await;
    commit_file(&path, "agent.txt", "a");
    std::fs::write(path.join("loose.txt"), "x").unwrap();
    let before = snapshot(&f, &path, &branch);
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::CONFLICT,
        "check_missing",
    );
    assert_eq!(snapshot(&f, &path, &branch), before);

    f.call("project.setWorktrees", json!({"on": true, "check": "true"}))
        .await
        .unwrap();
    git(f.dir.path(), &["checkout", "-q", "-b", "other"]);
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::CONFLICT,
        "worktree_dirty",
    );
    std::fs::remove_file(path.join("loose.txt")).unwrap();
    let before = snapshot(&f, &path, &branch);
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::CONFLICT,
        "base_moved",
    );
    assert_eq!(snapshot(&f, &path, &branch), before);
    git(f.dir.path(), &["checkout", "-q", "main"]);

    std::fs::remove_dir_all(&path).unwrap();
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::NOT_FOUND,
        "worktree_missing",
    );
}

#[tokio::test]
async fn g4_a_deleted_base_is_base_moved() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, Some("true")).await;
    commit_file(&path, "agent.txt", "a");
    git(f.dir.path(), &["checkout", "-q", "--detach"]);
    git(f.dir.path(), &["branch", "-D", "main"]);
    let before = git(f.dir.path(), &["rev-parse", &branch]);
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::CONFLICT,
        "base_moved",
    );
    assert_eq!(git(f.dir.path(), &["rev-parse", &branch]), before);
}

#[tokio::test]
async fn g4_a_conflict_is_aborted_and_lists_the_paths() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, Some("true")).await;
    commit_file(&path, "README.md", "from agent\n");
    commit_file(f.dir.path(), "README.md", "from base\n");
    let before = snapshot(&f, &path, &branch);
    let err = land(&f, &id).await.unwrap_err();
    assert_refused(&err, code::CONFLICT, "landing_conflict");
    assert!(err.message.contains("README.md"), "{}", err.message);
    assert_eq!(snapshot(&f, &path, &branch), before);
    assert!(!path.join(".git").is_dir());
    assert_eq!(git(&path, &["status", "--porcelain"]), "");
}

#[tokio::test]
async fn g4_a_failing_check_restores_the_branch_and_keeps_the_last_lines() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(
        &f,
        Some("seq 1 30; echo scribble > left.txt; echo oops >&2; exit 3"),
    )
    .await;
    commit_file(&path, "agent.txt", "a");
    commit_file(f.dir.path(), "base.txt", "b");
    let before = snapshot(&f, &path, &branch);
    let err = land(&f, &id).await.unwrap_err();
    assert_refused(&err, code::CONFLICT, "check_failed");
    assert!(err.message.contains("oops") && err.message.contains("30"));
    assert!(!err.message.contains("\n10\n"), "only the last 20 lines");
    assert_eq!(snapshot(&f, &path, &branch), before);
    assert!(!path.join("left.txt").exists());

    f.call(
        "project.setWorktrees",
        json!({"on": true, "check": "false"}),
    )
    .await
    .unwrap();
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::CONFLICT,
        "check_failed",
    );
    assert_eq!(snapshot(&f, &path, &branch), before);
}

#[tokio::test]
async fn g4_a_check_that_leaves_changes_fails() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, Some("echo x > made-by-check")).await;
    commit_file(&path, "agent.txt", "a");
    let before = snapshot(&f, &path, &branch);
    let err = land(&f, &id).await.unwrap_err();
    assert_refused(&err, code::CONFLICT, "check_failed");
    assert!(
        err.message.ends_with("check left changes"),
        "{}",
        err.message
    );
    assert_eq!(snapshot(&f, &path, &branch), before);
}

#[tokio::test]
async fn g4_a_dirty_project_checkout_is_base_dirty_only_when_it_would_be_touched() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, Some("true")).await;
    commit_file(&path, "agent.txt", "a");
    std::fs::write(f.dir.path().join("agent.txt"), "mine").unwrap();
    let before = snapshot(&f, &path, &branch);
    assert_refused(
        &land(&f, &id).await.unwrap_err(),
        code::CONFLICT,
        "base_dirty",
    );
    assert_eq!(snapshot(&f, &path, &branch), before);
    assert_eq!(
        std::fs::read_to_string(f.dir.path().join("agent.txt")).unwrap(),
        "mine"
    );

    std::fs::remove_file(f.dir.path().join("agent.txt")).unwrap();
    std::fs::write(f.dir.path().join("unrelated"), "mine").unwrap();
    land(&f, &id).await.unwrap();
    assert_eq!(
        std::fs::read_to_string(f.dir.path().join("unrelated")).unwrap(),
        "mine"
    );
}

#[tokio::test]
async fn g5_remove_saves_unlanded_work_and_deletes_the_agents_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let before = (
        git(f.dir.path(), &["branch", "--list"]),
        git(f.dir.path(), &["worktree", "list"]),
    );
    let (id, path, branch) = on(&f, None).await;
    commit_file(&path, "agent.txt", "a");
    std::fs::write(path.join("loose.txt"), "x").unwrap();
    f.call("rail.remove", json!({"id": id})).await.unwrap();
    assert!(!f.tree().await.iter().any(|n| n.id == id));
    assert!(!path.exists());
    assert_eq!(
        (
            git(f.dir.path(), &["branch", "--list"]),
            git(f.dir.path(), &["worktree", "list"])
        ),
        before
    );
    assert!(!git(f.dir.path(), &["branch", "--list"]).contains(&branch));
    let saved = branch.strip_prefix("roundup/agent-").unwrap_or(&branch);
    for (file, text) in [("agent.txt", "a"), ("loose.txt", "x")] {
        let held = format!("refs/roundup/saved/{saved}:{file}");
        assert_eq!(git(f.dir.path(), &["show", &held]), text);
    }
}

#[tokio::test]
async fn g5_remove_succeeds_when_the_base_moved_over_the_work_and_roundup_files_do_not_count() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, None).await;
    commit_file(&path, "agent.txt", "a");
    git(f.dir.path(), &["merge", "--ff-only", &branch]);
    std::fs::create_dir_all(path.join(".roundup")).unwrap();
    std::fs::write(path.join(".roundup/note"), "x").unwrap();

    f.call("rail.remove", json!({"id": id})).await.unwrap();

    assert!(!f.tree().await.iter().any(|n| n.id == id));
    assert!(!path.exists());
}

#[tokio::test]
async fn g5_a_write_while_stopping_is_saved_with_the_removed_agent() {
    let f = Fixture::in_git_project(
        "trap 'echo late > late.txt; exit' HUP INT TERM\necho up > up\nwhile :; do read -r line; done",
        Git::from_env(),
    );
    let (id, path, branch) = on(&f, None).await;
    crate::common::until_file(&path.join("up")).await;
    std::fs::remove_file(path.join("up")).unwrap();
    f.call("rail.remove", json!({"id": id})).await.unwrap();
    assert!(!path.exists());
    let saved = branch.strip_prefix("roundup/agent-").unwrap_or(&branch);
    let held = format!("refs/roundup/saved/{saved}:late.txt");
    assert_eq!(git(f.dir.path(), &["show", &held]), "late\n");
}

#[tokio::test]
async fn g5_remove_saves_commits_when_the_directory_is_already_gone() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, None).await;
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    commit_file(&path, "agent.txt", "a");
    std::fs::remove_dir_all(&path).unwrap();
    f.call("rail.remove", json!({"id": id})).await.unwrap();
    let saved = branch.strip_prefix("roundup/agent-").unwrap_or(&branch);
    let held = format!("refs/roundup/saved/{saved}:agent.txt");
    assert_eq!(git(f.dir.path(), &["show", &held]), "a");
}

#[tokio::test]
async fn g5_discard_drops_dirty_and_ahead_work_and_refuses_without_a_worktree() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let before = (
        git(f.dir.path(), &["branch", "--list"]),
        git(f.dir.path(), &["worktree", "list"]),
    );
    let plain = f.spawn(None, None).await.unwrap();
    let err = f
        .call("agent.discard", json!({"id": plain.id}))
        .await
        .unwrap_err();
    assert_refused(&err, code::NOT_FOUND, "no_worktree");
    f.call("rail.remove", json!({"id": plain.id}))
        .await
        .unwrap_or_default();

    let (id, path, _) = on(&f, None).await;
    commit_file(&path, "agent.txt", "a");
    std::fs::write(path.join("loose.txt"), "x").unwrap();
    assert_eq!(
        f.call("agent.discard", json!({"id": id})).await.unwrap(),
        Value::Null
    );
    assert!(!path.exists());
    assert!(f.tree().await.iter().all(|n| n.id != id));
    let after = (
        git(f.dir.path(), &["branch", "--list"]),
        git(f.dir.path(), &["worktree", "list"]),
    );
    assert_eq!(after, before);
}

#[tokio::test]
async fn g5_a_directory_already_gone_is_not_an_error() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let before = (
        git(f.dir.path(), &["branch", "--list"]),
        git(f.dir.path(), &["worktree", "list"]),
    );

    let (clean, path, _) = on(&f, None).await;
    f.call("agent.stop", json!({"id": clean})).await.unwrap();
    std::fs::remove_dir_all(&path).unwrap();
    f.call("rail.remove", json!({"id": clean})).await.unwrap();

    let (ahead, path, _) = on(&f, None).await;
    f.call("agent.stop", json!({"id": ahead})).await.unwrap();
    commit_file(&path, "agent.txt", "a");
    std::fs::remove_dir_all(&path).unwrap();
    let user = f.dir.path().join(".roundup/user-gone");
    git(
        f.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "user-gone",
            user.to_str().unwrap(),
        ],
    );
    std::fs::remove_dir_all(&user).unwrap();
    f.call("agent.discard", json!({"id": ahead})).await.unwrap();
    assert!(git(f.dir.path(), &["worktree", "list"]).contains("user-gone"));
    git(
        f.dir.path(),
        &["worktree", "remove", "--force", user.to_str().unwrap()],
    );
    git(f.dir.path(), &["branch", "-D", "user-gone"]);

    let after = (
        git(f.dir.path(), &["branch", "--list"]),
        git(f.dir.path(), &["worktree", "list"]),
    );
    assert_eq!(after, before);
}

#[tokio::test]
async fn g6_worktrees_are_found_by_stored_path_after_a_restart() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let (id, path, branch) = on(&f, Some("true")).await;
    commit_file(&path, "agent.txt", "a");
    std::fs::write(path.join("loose.txt"), "x").unwrap();
    let stranger = f.dir.path().join(".roundup/stranger");
    git(
        f.dir.path(),
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "user-branch",
            stranger.to_str().unwrap(),
        ],
    );
    let workstream = f.workstream("elsewhere", None).await;
    f.call(
        "rail.move",
        json!({"id": id, "parent": workstream, "index": 0}),
    )
    .await
    .unwrap();
    f.call("agent.stop", json!({"id": id})).await.unwrap();
    let tree = f.tree().await;
    let state = f
        .call("agent.worktreeState", json!({"id": id}))
        .await
        .unwrap();
    let lists = (
        git(f.dir.path(), &["branch", "--list"]),
        git(f.dir.path(), &["worktree", "list"]),
    );

    let f = f.reopen();
    let placed = |tree: &[contracts::agent::RailNode]| {
        tree.iter()
            .map(|n| (n.id.clone(), n.parent.clone(), n.worktree()))
            .collect::<Vec<_>>()
    };
    assert_eq!(placed(&f.tree().await), placed(&tree));
    assert_eq!(
        f.call("agent.worktreeState", json!({"id": id}))
            .await
            .unwrap(),
        state
    );
    assert_eq!(
        (
            git(f.dir.path(), &["branch", "--list"]),
            git(f.dir.path(), &["worktree", "list"])
        ),
        lists
    );
    assert_eq!(
        std::fs::read_to_string(path.join("loose.txt")).unwrap(),
        "x"
    );
    assert!(git(f.dir.path(), &["branch", "--list"]).contains(&branch));
    assert!(stranger.exists());

    assert!(f.tree().await.iter().all(|n| {
        n.worktree()
            .as_ref()
            .is_none_or(|w| w.branch != "user-branch")
    }));
    assert!(
        f.call("agent.discard", json!({"id": "user-branch"}))
            .await
            .is_err()
    );
    assert!(stranger.exists());

    std::fs::remove_dir_all(&path).unwrap();
    let f = f.reopen();
    let err = f
        .call("agent.worktreeState", json!({"id": id}))
        .await
        .unwrap_err();
    assert_refused(&err, code::NOT_FOUND, "worktree_missing");
    assert!(f.tree().await.iter().any(|n| n.id == id));
}

#[test]
fn af8717k_a_resume_check_of_a_gone_folder_is_not_found() {
    let dir = tempfile::tempdir().unwrap();
    let worktree = agents::worktree::Worktree {
        path: dir.path().join("gone"),
        branch: "b".into(),
        base: "main".into(),
        adopted: false,
        agent: None,
        location: None,
    };

    let err = Git::from_env()
        .verify_resumable(dir.path(), &worktree)
        .unwrap_err();

    assert_refused(&err, code::NOT_FOUND, "worktree_gone");
}

fn track_origin(f: &Fixture) -> PathBuf {
    let remote = f.dir.path().join("remote.git");
    let second = f.dir.path().join("second");
    git(
        f.dir.path(),
        &[
            "init",
            "-q",
            "--bare",
            "-b",
            "main",
            remote.to_str().unwrap(),
        ],
    );
    git(
        f.dir.path(),
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(f.dir.path(), &["push", "-q", "-u", "origin", "main"]);
    git(
        f.dir.path(),
        &[
            "clone",
            "-q",
            remote.to_str().unwrap(),
            second.to_str().unwrap(),
        ],
    );
    git(&second, &["config", "user.email", "t@example.com"]);
    git(&second, &["config", "user.name", "t"]);
    second
}

#[tokio::test]
async fn lr8672e_remove_drops_landed_leftovers_without_a_prompt() {
    let fetches = Fetches::new();
    let f = Fixture::in_git_project("sleep 30", fetches.git());
    let second = track_origin(&f);
    let (id, path, _) = on(&f, None).await;
    fetches.ended(f.dir.path(), 2).await;
    commit_file(&path, "agent.txt", "a");
    std::fs::write(path.join("loose.txt"), "x").unwrap();
    git(&second, &["fetch", "-q", path.to_str().unwrap(), "HEAD"]);
    git(&second, &["cherry-pick", "FETCH_HEAD"]);
    std::fs::write(second.join("loose.txt"), "x").unwrap();
    git(&second, &["add", "."]);
    git(&second, &["commit", "-qm", "loose"]);
    git(&second, &["push", "-q"]);
    git(f.dir.path(), &["fetch", "-q"]);
    f.call("rail.remove", json!({"id": id})).await.unwrap();
    assert!(!path.exists());
}

#[tokio::test]
async fn lr8672e_remove_with_an_unlanded_file_saves_it_and_not_what_landed() {
    let fetches = Fetches::new();
    let f = Fixture::in_git_project("sleep 30", fetches.git());
    let second = track_origin(&f);
    let (id, path, branch) = on(&f, None).await;
    fetches.ended(f.dir.path(), 2).await;
    std::fs::write(path.join("held.txt"), "x").unwrap();
    std::fs::write(path.join("mine.txt"), "y").unwrap();
    std::fs::write(second.join("held.txt"), "x").unwrap();
    git(&second, &["add", "."]);
    git(&second, &["commit", "-qm", "held"]);
    git(&second, &["push", "-q"]);
    git(f.dir.path(), &["fetch", "-q"]);
    f.call("rail.remove", json!({"id": id})).await.unwrap();
    assert!(!path.exists());
    let saved = branch.strip_prefix("roundup/agent-").unwrap_or(&branch);
    let held = format!("refs/roundup/saved/{saved}:mine.txt");
    assert_eq!(git(f.dir.path(), &["show", &held]), "y");
}

fn fake_login_shell(dir: &Path, bin: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let shell = dir.join("login-shell");
    std::fs::write(
        &shell,
        format!(
            "#!/bin/sh\nshift\nPATH={}:\"$PATH\"; export PATH\nexec sh \"$@\"\n",
            bin.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    shell
}

fn login_fixture() -> (Fixture, tempfile::TempDir) {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let stub = bin.join("stub-program");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let shell = fake_login_shell(home.path(), &bin);
    (
        Fixture::in_git_project("sleep 30", Git::from_env().with_shell(shell)),
        home,
    )
}

#[tokio::test]
async fn g19_the_check_finds_a_program_on_the_login_shell_path() {
    let (f, _home) = login_fixture();
    let (id, path, _branch) = on(&f, Some("stub-program")).await;
    commit_file(&path, "agent.txt", "a");
    land(&f, &id).await.unwrap();
    assert!(f.dir.path().join("agent.txt").exists());
}

#[tokio::test]
async fn g19_a_missing_program_is_named_with_the_path_searched() {
    let (f, _home) = login_fixture();
    let (id, path, branch) = on(&f, Some("no-such-program")).await;
    commit_file(&path, "agent.txt", "a");
    let before = snapshot(&f, &path, &branch);
    let err = land(&f, &id).await.unwrap_err();
    assert_refused(&err, code::CONFLICT, "check_failed");
    assert!(
        err.message
            .contains("no-such-program: command not found; searched PATH="),
        "{}",
        err.message
    );
    assert_eq!(snapshot(&f, &path, &branch), before);
}

fn picky_login_shell(dir: &Path, bin: &Path) -> PathBuf {
    use std::os::unix::fs::PermissionsExt;
    let shell = dir.join("picky-shell");
    std::fs::write(
        &shell,
        format!(
            "#!/bin/sh\ncase \"$*\" in *'eval'*|*'$'*|*';'*) echo 'syntax error' >&2; exit 2;; esac\necho {}:\"$PATH\"\n",
            bin.display()
        ),
    )
    .unwrap();
    std::fs::set_permissions(&shell, std::fs::Permissions::from_mode(0o755)).unwrap();
    shell
}

fn picky_fixture() -> (Fixture, tempfile::TempDir) {
    use std::os::unix::fs::PermissionsExt;
    let home = tempfile::tempdir().unwrap();
    let bin = home.path().join("bin");
    std::fs::create_dir(&bin).unwrap();
    let stub = bin.join("stub-program");
    std::fs::write(&stub, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&stub, std::fs::Permissions::from_mode(0o755)).unwrap();
    let shell = picky_login_shell(home.path(), &bin);
    (
        Fixture::in_git_project("sleep 30", Git::from_env().with_shell(shell)),
        home,
    )
}

#[tokio::test]
async fn g20_a_non_posix_login_shell_still_runs_the_check() {
    let (f, _home) = picky_fixture();
    let (id, path, _branch) = on(&f, Some("stub-program && true")).await;
    commit_file(&path, "agent.txt", "a");
    land(&f, &id).await.unwrap();
    assert!(f.dir.path().join("agent.txt").exists());
}

#[tokio::test]
async fn g20_a_failing_check_under_such_a_shell_is_check_failed() {
    let (f, _home) = picky_fixture();
    let (id, path, branch) = on(&f, Some("false")).await;
    commit_file(&path, "agent.txt", "a");
    let before = snapshot(&f, &path, &branch);
    let err = land(&f, &id).await.unwrap_err();
    assert_refused(&err, code::CONFLICT, "check_failed");
    assert_eq!(snapshot(&f, &path, &branch), before);
}
