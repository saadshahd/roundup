use std::os::unix::fs::symlink;
use std::path::Path;

use contracts::extension::Panel;
use serde_json::json;

use super::super::panels::invalid;

fn refused(path: &Path, root: &Path) -> bool {
    let panel: Panel = serde_json::from_value(json!({
        "root": "root",
        "elements": {
            "root": { "kind": "path", "steps": [
                { "mark": "done", "name": "x", "file": { "text": "f", "path": path } }
            ] },
        }
    }))
    .unwrap();
    invalid(&panel, &[root]).is_some()
}

#[test]
fn hu221_a_symlink_out_of_the_worktree_is_refused() {
    let tree = tempfile::tempdir().unwrap();
    symlink("/etc", tree.path().join("link")).unwrap();
    assert!(refused(&tree.path().join("link/passwd"), tree.path()));
}

#[test]
fn hu221_a_symlink_inside_the_worktree_is_accepted() {
    let tree = tempfile::tempdir().unwrap();
    std::fs::create_dir(tree.path().join("real")).unwrap();
    std::fs::write(tree.path().join("real/a.md"), "x").unwrap();
    symlink(tree.path().join("real"), tree.path().join("link")).unwrap();
    assert!(!refused(&tree.path().join("link/a.md"), tree.path()));
}

#[test]
fn hu221_a_missing_file_is_judged_by_its_parent() {
    let tree = tempfile::tempdir().unwrap();
    assert!(!refused(&tree.path().join("later/plan.md"), tree.path()));
    symlink("/etc", tree.path().join("link")).unwrap();
    assert!(refused(&tree.path().join("link/missing/x"), tree.path()));
}
