use std::path::Path;

use contracts::extension::Panel;
use serde_json::json;

use super::super::panels::{invalid, todo_roots};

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

#[test]
fn hu216_a_file_in_a_real_worktree_or_its_git_folder_is_accepted_and_the_extension_folder_is_not() {
    let dir = tempfile::tempdir().unwrap();
    let (top, git, ext) = (
        dir.path().join("wt"),
        dir.path().join("repo/.git/worktrees/wt"),
        dir.path().join("ext"),
    );
    for folder in [&top, &git, &ext] {
        std::fs::create_dir_all(folder).unwrap();
    }
    std::fs::write(top.join(".git"), format!("gitdir: {}\n", git.display())).unwrap();
    let roots = todo_roots([top.clone()].into_iter());
    let roots: Vec<&Path> = roots.iter().map(|root| root.as_path()).collect();
    for (path, ok) in [
        (top.join("plan.md"), true),
        (git.join("plan.md"), true),
        (ext.join("plan.md"), false),
    ] {
        let step = json!({ "mark": "done", "name": "x", "file": { "text": "f", "path": path } });
        assert_eq!(invalid(&panel(step), &roots).is_none(), ok, "{path:?}");
    }
}

#[test]
fn hu209_a_label_a_long_note_and_a_row_button_are_checked() {
    let labelled = json!({ "mark": "done", "name": "x", "at": { "kind": "label", "text": "Reviewer" }, "note": "n".repeat(300) });
    assert_eq!(invalid(&panel(labelled), &[]), None);
    let blank = json!({ "mark": "done", "name": "x", "at": { "kind": "label", "text": "" } });
    assert!(invalid(&panel(blank), &[]).is_some());
    let too_long = json!({ "mark": "done", "name": "x", "note": "n".repeat(601) });
    assert!(invalid(&panel(too_long), &[]).is_some());
    let row = |note: String| -> Panel {
        serde_json::from_value(json!({
            "root": "b",
            "elements": { "b": { "kind": "button", "label": "L", "action": { "name": "a" }, "row": { "note": note, "selected": true } } }
        }))
        .unwrap()
    };
    assert_eq!(invalid(&row("Done when".into()), &[]), None);
    assert!(invalid(&row("n".repeat(201)), &[]).is_some());
}
