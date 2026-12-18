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
