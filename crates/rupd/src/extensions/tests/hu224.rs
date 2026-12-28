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
fn hu224_a_dangling_symlink_out_of_the_worktree_is_refused() {
    let tree = tempfile::tempdir().unwrap();
    symlink("/etc/roundup-hu224-missing", tree.path().join("link")).unwrap();
    assert!(refused(&tree.path().join("link"), tree.path()));
}

#[test]
fn hu224_a_dangling_symlink_inside_the_worktree_is_accepted() {
    let tree = tempfile::tempdir().unwrap();
    symlink(tree.path().join("later.md"), tree.path().join("link")).unwrap();
    assert!(!refused(&tree.path().join("link"), tree.path()));
}
