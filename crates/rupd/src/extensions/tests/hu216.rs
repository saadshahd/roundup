use std::path::Path;

use contracts::extension::Panel;
use serde_json::json;

use super::super::panels::invalid;

fn panel(step: serde_json::Value) -> Panel {
    serde_json::from_value(json!({
        "root": "root",
        "elements": {
            "root": { "kind": "split", "left": ["note"], "right": ["path"] },
            "note": { "kind": "text", "text": "x" },
            "path": { "kind": "path", "steps": [step] },
        }
    }))
    .unwrap()
}

fn roots() -> [&'static Path; 1] {
    [Path::new("/repo")]
}

#[test]
fn hu216_a_split_and_a_step_with_the_new_fields_are_accepted() {
    let step = json!({
        "mark": "at-fault", "name": "Build", "id": "build", "children": ["note"],
        "button": { "label": "Skip", "action": { "name": "skip" }, "after": "note" },
        "file": { "text": "plan.md", "path": "/repo/.git/plan.md" },
    });
    assert_eq!(invalid(&panel(step), &roots()), None);
}

#[test]
fn hu216_a_file_outside_the_worktree_or_git_folder_is_refused() {
    for path in [
        "/etc/passwd",
        "/repo/../etc/passwd",
        "plan.md",
        "/repository/x",
    ] {
        let step = json!({ "mark": "done", "name": "x", "file": { "text": "f", "path": path } });
        assert!(invalid(&panel(step), &roots()).is_some(), "{path}");
    }
}

#[test]
fn hu216_a_step_with_children_needs_its_own_id_and_a_known_child() {
    let no_id = json!({ "mark": "done", "name": "x", "children": ["note"] });
    assert!(invalid(&panel(no_id), &roots()).is_some());
    let unknown = json!({ "mark": "done", "name": "x", "id": "a", "children": ["nope"] });
    assert!(invalid(&panel(unknown), &roots()).is_some());
}

#[test]
fn hu216_other_panels_do_not_change() {
    let step = json!({ "mark": "done", "name": "x" });
    assert_eq!(invalid(&panel(step), &[]), None);
}
