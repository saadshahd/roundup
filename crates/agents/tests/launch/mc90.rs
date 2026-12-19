use super::mc89::{git, on_a};

#[test]
fn mc90_failed_move_restores_uncommitted_edits() {
    let t = on_a();
    let before = git(&t.worktree.path, &["rev-parse", "HEAD"]);
    *t.core.refuse_writes.lock().unwrap() = true;
    assert!(t.move_to_b().is_err());
    assert_eq!(
        git(&t.worktree.path, &["status", "--porcelain"]),
        "?? wip.txt"
    );
    assert_eq!(git(&t.worktree.path, &["rev-parse", "HEAD"]), before);
    let origin = t.root.join("origin.git");
    assert_eq!(git(&origin, &["branch", "--list", &t.worktree.branch]), "");
}

fn holds_branch(t: &super::mc89::OnA) -> (std::path::PathBuf, String) {
    let to = format!("HEAD:refs/heads/{}", t.worktree.branch);
    git(&t.worktree.path, &["push", "-q", "origin", &to]);
    (
        t.root.join("origin.git"),
        git(&t.worktree.path, &["rev-parse", "HEAD"]),
    )
}

#[test]
fn mc91_a_failed_move_resets_a_branch_origin_already_held() {
    let t = on_a();
    let (origin, held) = holds_branch(&t);
    *t.core.refuse_writes.lock().unwrap() = true;
    assert!(t.move_to_b().is_err());
    assert_eq!(git(&origin, &["rev-parse", &t.worktree.branch]), held);
    assert_eq!(git(&origin, &["log", "--all", "--grep=Move to b"]), "");
    assert_eq!(git(&t.worktree.path, &["rev-parse", "HEAD"]), held);
    assert_eq!(
        git(&t.worktree.path, &["status", "--porcelain"]),
        "?? wip.txt"
    );
}

#[test]
fn mc91_a_refused_push_leaves_a_held_branch_at_its_commit() {
    let t = on_a();
    let (origin, held) = holds_branch(&t);
    let hook = origin.join("hooks/pre-receive");
    std::fs::write(&hook, "#!/bin/sh\nexit 1\n").unwrap();
    std::fs::set_permissions(&hook, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert!(t.move_to_b().is_err());
    assert_eq!(git(&origin, &["rev-parse", &t.worktree.branch]), held);
    assert_eq!(git(&t.worktree.path, &["rev-parse", "HEAD"]), held);
    assert_eq!(
        git(&t.worktree.path, &["status", "--porcelain"]),
        "?? wip.txt"
    );
}
