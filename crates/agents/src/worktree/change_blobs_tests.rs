#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::path::Path;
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

#[test]
fn whc1a_both_sides_outlive_commit_merge_and_removed_worktree() {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    let (project, tree, remote) = (root.join("p"), root.join("w"), root.join("r.git"));
    std::fs::create_dir_all(&project).unwrap();
    git(&project, &["init", "-q", "-b", "main"]);
    std::fs::write(project.join("kept.txt"), "one\n").unwrap();
    std::fs::write(project.join("gone.txt"), "bye\n").unwrap();
    git(&project, &["add", "."]);
    git(&project, &["commit", "-qm", "seed"]);
    git(&root, &["init", "-q", "--bare", remote.to_str().unwrap()]);
    git(
        &project,
        &["remote", "add", "origin", remote.to_str().unwrap()],
    );
    git(
        &project,
        &[
            "worktree",
            "add",
            "-q",
            "-b",
            "work",
            tree.to_str().unwrap(),
        ],
    );

    let reads = Git::from_env();
    let head = git(&tree, &["rev-parse", "HEAD"]);
    let before_kept = reads
        .side_at_commit(&tree, &head, "kept.txt")
        .unwrap()
        .unwrap();
    let before_gone = reads
        .side_at_commit(&tree, &head, "gone.txt")
        .unwrap()
        .unwrap();
    assert_eq!(reads.side_at_commit(&tree, &head, "new.txt").unwrap(), None);

    std::fs::write(tree.join("kept.txt"), "two\n").unwrap();
    std::fs::write(tree.join("new.txt"), "fresh\n").unwrap();
    std::fs::remove_file(tree.join("gone.txt")).unwrap();
    let after_kept = reads
        .side_of_file(&tree, &tree.join("kept.txt"))
        .unwrap()
        .unwrap();
    let after_new = reads
        .side_of_file(&tree, &tree.join("new.txt"))
        .unwrap()
        .unwrap();
    assert_eq!(
        reads.side_of_file(&tree, &tree.join("gone.txt")).unwrap(),
        None
    );

    let kept: Vec<String> = [&before_kept, &before_gone, &after_kept, &after_new]
        .iter()
        .map(|side| side.blob.clone())
        .collect();
    reads.keep_changes(&project, "ws", &kept).unwrap();

    git(&tree, &["add", "-A"]);
    git(&tree, &["commit", "-qm", "work"]);
    git(&project, &["merge", "-q", "--no-edit", "work"]);
    git(&project, &["push", "-q", "origin", "main"]);
    git(
        &project,
        &["worktree", "remove", "--force", tree.to_str().unwrap()],
    );
    git(&project, &["branch", "-D", "work"]);
    git(&project, &["reset", "-q", "--hard", "HEAD~1"]);
    git(&project, &["reflog", "expire", "--expire=now", "--all"]);
    git(&project, &["gc", "-q", "--prune=now"]);

    let read = |side: &crate::worktree::Side| reads.change_blob(&project, &side.blob).unwrap();
    assert_eq!(read(&before_kept), b"one\n");
    assert_eq!(read(&before_gone), b"bye\n");
    assert_eq!(read(&after_kept), b"two\n");
    assert_eq!(read(&after_new), b"fresh\n");
    assert_eq!(reads.kept_changes(&project, "ws").len(), 4);

    reads.keep_changes(&project, "ws", &[]).unwrap();
    assert!(reads.kept_changes(&project, "ws").is_empty());
}

#[test]
fn whc1d_oversize_is_hashed_but_not_stored() {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    git(&root, &["init", "-q", "-b", "main"]);
    let big = root.join("big.bin");
    std::fs::write(&big, vec![7u8; 4 * 1024 * 1024 + 1]).unwrap();
    let reads = Git::from_env();
    let side = reads.side_of_file(&root, &big).unwrap().unwrap();
    assert!(!side.stored);
    assert!(reads.change_blob(&root, &side.blob).is_none());
}
