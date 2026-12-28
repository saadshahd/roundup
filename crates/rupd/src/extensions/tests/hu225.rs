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
fn hu225_a_dangling_symlink_climbing_out_through_a_missing_folder_is_refused() {
    let outer = tempfile::tempdir().unwrap();
    let tree = outer.path().join("wt");
    std::fs::create_dir(&tree).unwrap();
    symlink("missing/../../outside", tree.join("link")).unwrap();
    assert!(refused(&tree.join("link"), &tree));
}

#[test]
fn hu225_a_dangling_symlink_climbing_back_inside_is_accepted() {
    let outer = tempfile::tempdir().unwrap();
    let tree = outer.path().join("wt");
    std::fs::create_dir(&tree).unwrap();
    symlink("missing/../inside", tree.join("link")).unwrap();
    assert!(!refused(&tree.join("link"), &tree));
}
