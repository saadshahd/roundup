#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::worktree::Git;

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8_lossy(&out.stdout).trim().to_owned()
}

fn write(dir: &Path, name: &str, text: &str) -> String {
    let path = dir.join(name);
    std::fs::write(&path, text).unwrap();
    path.display().to_string()
}

fn init(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    write(dir, "seed.txt", "seed\n");
    git(dir, &["add", "."]);
    git(dir, &["commit", "-qm", "seed"]);
}

fn worktree(project: &Path, to: &Path, branch: &str) {
    git(
        project,
        &["worktree", "add", "-q", "-b", branch, to.to_str().unwrap()],
    );
}

fn root() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    (tmp, root)
}

#[test]
fn cwl1a_only_the_projects_repositories_come_back() {
    let (_tmp, root) = root();
    let (project, outside, tree) = (
        root.join("project"),
        root.join("memory"),
        root.join("agents/wt"),
    );
    init(&project);
    init(&outside);
    std::fs::create_dir_all(root.join("agents")).unwrap();
    worktree(&project, &tree, "agent");
    let in_project = write(&project, "seed.txt", "changed\n");
    let in_tree = write(&tree, "mine.txt", "m\n");
    git(&tree, &["add", "."]);
    git(&tree, &["commit", "-qm", "mine"]);
    let in_outside = write(&outside, "seed.txt", "changed\n");

    let groups = Git::from_env().owned_groups(&project, &[in_project, in_tree, in_outside]);

    let found: Vec<_> = groups
        .iter()
        .map(|group| (group.repo.as_str(), group.branch.as_str()))
        .collect();
    assert_eq!(
        found,
        [
            (project.to_str().unwrap(), "agent"),
            (project.to_str().unwrap(), "main")
        ]
    );
}

#[test]
fn cwl1b_nothing_left_lists_nothing() {
    let (_tmp, root) = root();
    let (remote, project, other) = (
        root.join("remote.git"),
        root.join("project"),
        root.join("other"),
    );
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    init(&project);
    git(
        &project,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&project, &["push", "-q", "-u", "origin", "main"]);
    git(&project, &["remote", "set-head", "origin", "main"]);
    let tree = root.join("agent");
    worktree(&project, &tree, "agent");
    let merged = write(&tree, "merged.txt", "m\n");
    let open = write(&tree, "open.txt", "o\n");
    git(&tree, &["add", "."]);
    git(&tree, &["commit", "-qm", "agent"]);
    git(&root, &["clone", "-q", remote.to_str().unwrap(), "other"]);
    write(&other, "merged.txt", "m\n");
    git(&other, &["add", "."]);
    git(&other, &["commit", "-qm", "merged"]);
    git(&other, &["push", "-q", "origin", "main"]);
    git(&project, &["fetch", "-q", "origin"]);
    let untouched = write(&project, "seed.txt", "seed\n");

    let groups = Git::from_env().owned_groups(&project, &[merged, open, untouched]);

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].branch, "agent");
    let files: Vec<_> = groups[0]
        .files
        .iter()
        .map(|file| file.path.as_str())
        .collect();
    assert_eq!(files, ["open.txt"]);
}

#[test]
fn u9463a_a_shared_checkout_lists_the_files_its_commits_changed() {
    let (_tmp, root) = root();
    let (remote, project) = (root.join("remote.git"), root.join("project"));
    std::fs::create_dir_all(&remote).unwrap();
    git(&remote, &["init", "-q", "--bare", "-b", "main"]);
    init(&project);
    git(
        &project,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(&project, &["push", "-q", "-u", "origin", "main"]);
    git(&project, &["remote", "set-head", "origin", "main"]);
    let git_ = Git::from_env();
    let start = git(&project, &["rev-parse", "HEAD"]);
    git(&project, &["checkout", "-q", "-b", "feature"]);
    let edited = write(&project, "edited.txt", "e\n");
    let by_shell = write(&project, "committed.txt", "c\n");
    write(&project, "hand.txt", "another hand's\n");
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "work"]);
    let starts = vec![(std::fs::canonicalize(&project).unwrap(), start)];

    let groups = git_.owned_groups_since(&project, &[edited, by_shell], &starts);

    assert_eq!(groups.len(), 1);
    assert_eq!(groups[0].branch, "feature");
    let mut files: Vec<_> = groups[0].files.iter().map(|f| f.path.as_str()).collect();
    files.sort_unstable();
    assert_eq!(files, ["committed.txt", "edited.txt"]);
}
#[test]
fn cho1c_a_slow_git_is_never_told_as_a_refused_file_or_as_no_changes() {
    let dir = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(dir.path()).unwrap();
    let git = |args: &[&str]| {
        assert!(
            std::process::Command::new("git")
                .current_dir(&root)
                .args(["-c", "user.name=t", "-c", "user.email=t@t"])
                .args(args)
                .output()
                .unwrap()
                .status
                .success()
        );
    };
    git(&["init", "-q", "-b", "main"]);
    std::fs::write(root.join("a.txt"), "one\n").unwrap();
    git(&["add", "-A"]);
    git(&["commit", "-qm", "seed"]);
    git(&["checkout", "-qb", "own/x"]);
    std::fs::write(root.join("a.txt"), "two\n").unwrap();
    let edits = [root.join("a.txt").display().to_string()];
    let reader = Git::from_env();
    let groups = reader.owned_groups(&root, &edits);
    assert_eq!(groups[0].files.len(), 1);
    let key = contracts::agent::OwnedGroupKey {
        repo: groups[0].repo.clone(),
        branch: groups[0].branch.clone(),
        checkout: groups[0].checkout.clone(),
        base_commit: groups[0].base_commit.clone(),
    };
    let late = reader.with_bound(std::time::Duration::ZERO).bounded();
    let read = late
        .compare_group_file(
            &edits,
            &key,
            "a.txt",
            contracts::agent::CompareTarget::Tree,
            None,
        )
        .unwrap_err()
        .message;
    let list = late
        .read_owned_groups(&root, &edits, &[])
        .unwrap_err()
        .message;
    for message in [&read, &list] {
        assert!(
            message.starts_with(crate::worktree::failed("").message.trim_end())
                && message.contains("bound"),
            "{message}"
        );
    }
}
