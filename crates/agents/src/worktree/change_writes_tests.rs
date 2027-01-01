#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::collections::{BTreeMap, HashSet};
use std::path::{Path, PathBuf};
use std::process::Command;

use serde_json::{Value, json};

use super::ChangeWrite;
use crate::hooks::{Shell, writes};
use crate::worktree::{Git, Side};

fn try_git(dir: &Path, args: &[&str]) -> bool {
    Command::new("git")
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
        .unwrap()
        .status
        .success()
}

fn git(dir: &Path, args: &[&str]) {
    assert!(try_git(dir, args), "git {args:?}");
}

fn put(dir: &Path, name: &str, text: &str) {
    std::fs::write(dir.join(name), text).unwrap();
}

fn checkout() -> (tempfile::TempDir, PathBuf) {
    let tmp = tempfile::tempdir().unwrap();
    let root = std::fs::canonicalize(tmp.path()).unwrap();
    git(&root, &["init", "-q", "--bare", "-b", "main", "origin.git"]);
    git(
        &root,
        &[
            "clone",
            "-q",
            &root.join("origin.git").display().to_string(),
            "work",
        ],
    );
    let work = root.join("work");
    for name in ["a.txt", "b.txt", "c.txt"] {
        put(&work, name, &format!("seed of {name}\n"));
    }
    git(&work, &["add", "-A"]);
    git(&work, &["commit", "-q", "-m", "seed"]);
    git(&work, &["push", "-q", "-u", "origin", "main"]);
    git(&work, &["remote", "set-head", "origin", "main"]);
    (tmp, work)
}

type Texts = BTreeMap<String, (Option<String>, Option<String>)>;

fn texts(reads: &Git, work: &Path, found: &[ChangeWrite]) -> Texts {
    let read = |side: &Option<Side>| {
        let side = side.as_ref()?;
        Some(String::from_utf8(reads.change_blob(work, &side.blob).unwrap()).unwrap())
    };
    found
        .iter()
        .map(|write| {
            (
                write.path.clone(),
                (read(&write.before), read(&write.after)),
            )
        })
        .collect()
}

fn call(work: &Path, act: impl FnOnce()) -> Texts {
    let reads = Git::from_env();
    let project = work.parent().unwrap();
    let mut before = reads.list_before(work, &[]);
    reads.mark_before(&mut before);
    act();
    let changed = reads.changed_since(&before);
    let found = reads.shell_writes(project, &before, &changed, &HashSet::new());
    texts(&reads, work, &found)
}

fn edited() -> (tempfile::TempDir, PathBuf) {
    let fixture = checkout();
    put(&fixture.1, "a.txt", "the Agent's edit\n");
    fixture
}

fn branch_with(work: &Path, name: &str, file: &str, text: &str) {
    git(work, &["checkout", "-q", "-b", name]);
    put(work, file, text);
    git(work, &["commit", "-q", "-am", name]);
    git(work, &["checkout", "-q", "main"]);
}

type Step = Box<dyn Fn(&Path)>;

fn nothing() -> Step {
    Box::new(|_| {})
}

#[test]
fn whc1b_git_rewrites_are_not_writes() {
    let cases: Vec<(&str, Step, Step)> = vec![
        (
            "checkout",
            Box::new(|work| branch_with(work, "other", "b.txt", "other b\n")),
            Box::new(|work| git(work, &["checkout", "-q", "other"])),
        ),
        (
            "pull",
            Box::new(|work| {
                let root = work.parent().unwrap();
                git(root, &["clone", "-q", "origin.git", "other"]);
                let other = root.join("other");
                put(&other, "b.txt", "pulled b\n");
                git(&other, &["commit", "-q", "-am", "pulled"]);
                git(&other, &["push", "-q", "origin", "main"]);
            }),
            Box::new(|work| git(work, &["pull", "-q", "--ff-only"])),
        ),
        (
            "merge",
            Box::new(|work| {
                branch_with(work, "other", "b.txt", "other b\n");
                put(work, "c.txt", "main c\n");
                git(work, &["commit", "-q", "-m", "main", "c.txt"]);
            }),
            Box::new(|work| git(work, &["merge", "-q", "-m", "merge", "other"])),
        ),
        (
            "a merge stopped on a conflict",
            Box::new(|work| {
                branch_with(work, "other", "b.txt", "other b\n");
                put(work, "b.txt", "main b\n");
                git(work, &["commit", "-q", "-m", "main", "b.txt"]);
            }),
            Box::new(|work| assert!(!try_git(work, &["merge", "-q", "other"]))),
        ),
        (
            "a squash merge",
            Box::new(|work| branch_with(work, "other", "b.txt", "other b\n")),
            Box::new(|work| git(work, &["merge", "-q", "--squash", "other"])),
        ),
        (
            "rebase",
            Box::new(|work| {
                branch_with(work, "feature", "b.txt", "feature b\n");
                put(work, "c.txt", "main c\n");
                git(work, &["commit", "-q", "-am", "main"]);
                git(work, &["checkout", "-q", "feature"]);
            }),
            Box::new(|work| git(work, &["rebase", "-q", "--autostash", "main"])),
        ),
        (
            "reset",
            Box::new(|work| {
                put(work, "c.txt", "later c\n");
                git(work, &["commit", "-q", "-m", "later", "c.txt"]);
            }),
            Box::new(|work| git(work, &["reset", "-q", "HEAD~1"])),
        ),
        (
            "stash",
            nothing(),
            Box::new(|work| git(work, &["stash", "-q"])),
        ),
    ];
    for (name, setup, act) in cases {
        let (_tmp, work) = edited();
        setup(&work);
        let found = call(&work, || act(&work));
        assert_eq!(found, Texts::new(), "{name}");
    }

    let (_tmp, work) = edited();
    git(&work, &["stash", "-q"]);
    assert_eq!(
        call(&work, || git(&work, &["stash", "pop", "-q"])),
        Texts::new(),
        "stash pop"
    );

    let (_tmp, work) = checkout();
    git(&work, &["checkout", "-q", "-b", "feature"]);
    let found = call(&work, || {
        put(&work, "b.txt", "committed b\n");
        git(&work, &["commit", "-q", "-am", "edit"]);
        git(&work, &["checkout", "-q", "main"]);
    });
    assert_eq!(
        found,
        Texts::from([(
            "b.txt".to_owned(),
            (
                Some("seed of b.txt\n".to_owned()),
                Some("committed b\n".to_owned())
            )
        )])
    );

    let (_tmp, work) = edited();
    assert_eq!(
        call(&work, || git(
            &work,
            &["commit", "-q", "-am", "someone else's edit"]
        )),
        Texts::new(),
        "commit of another hand's edit"
    );

    let (_tmp, work) = edited();
    let found = call(&work, || git(&work, &["checkout", "--", "a.txt"]));
    assert_eq!(
        found,
        Texts::from([(
            "a.txt".to_owned(),
            (
                Some("the Agent's edit\n".to_owned()),
                Some("seed of a.txt\n".to_owned())
            )
        )])
    );
}

fn file_payloads(engine: &str, file: &str) -> (Value, Value) {
    let cwd = Path::new(file).parent().unwrap().display().to_string();
    let named = |event: &str| match engine {
        "claude" => {
            json!({"hook_event_name": event, "tool_name": "Write", "tool_input": {"file_path": file}})
        }
        "codex" => json!({
            "hook_event_name": event, "turn_id": "t", "tool_name": "apply_patch", "cwd": cwd,
            "tool_input": {"command": format!("*** Begin Patch\n*** Update File: {file}\n*** End Patch")}
        }),
        "agy" => json!({
            "hookEventName": event, "cwd": cwd,
            "toolCall": {"name": "write_file", "args": {"Path": file}}
        }),
        _ => json!({
            "type": if event == "PreToolUse" { "tool.execute.before" } else { "tool.execute.after" },
            "tool": "write", "status": "completed", "path": file, "directory": cwd
        }),
    };
    (named("PreToolUse"), named("PostToolUse"))
}

fn shell_payloads(engine: &str) -> (Value, Value) {
    let named = |event: &str| match engine {
        "claude" => json!({"hook_event_name": event, "tool_name": "Bash"}),
        "codex" => json!({"hook_event_name": event, "turn_id": "t", "tool_name": "Bash"}),
        "agy" => json!({"hookEventName": event, "toolCall": {"name": "run_command", "args": {}}}),
        _ => json!({
            "type": if event == "PreToolUse" { "tool.execute.before" } else { "tool.execute.after" },
            "tool": "shell"
        }),
    };
    (named("PreToolUse"), named("PostToolUse"))
}

#[test]
fn whc1c_each_engine_keeps_before_and_after() {
    for engine in ["claude", "codex", "agy", "opencode"] {
        let (_tmp, work) = checkout();
        let reads = Git::from_env();
        let project = work.parent().unwrap();
        let file = work.join("a.txt").display().to_string();

        let (pre, post) = file_payloads(engine, &file);
        let ahead = writes(&pre);
        assert!(ahead.paths.is_empty(), "{engine}");
        assert_eq!(ahead.before, std::slice::from_ref(&file), "{engine}");
        let side = reads.file_pre(project, &ahead.before[0]).unwrap();
        put(&work, "a.txt", "after the tool\n");
        let done = writes(&post);
        assert_eq!(done.paths, std::slice::from_ref(&file), "{engine}");
        let starts = Vec::new();
        let found = reads
            .file_write(project, &done.paths[0], Some(side), &starts)
            .unwrap();
        assert_eq!(
            texts(&reads, &work, &[found]),
            Texts::from([(
                "a.txt".to_owned(),
                (Some("after the tool\n".to_owned()), None)
            )])
            .into_iter()
            .map(|(path, (_, after))| (
                path,
                (
                    Some("seed of a.txt\n".to_owned()),
                    after.or(Some("after the tool\n".to_owned()))
                )
            ))
            .collect::<Texts>(),
            "{engine} file tool"
        );

        let (start, end) = shell_payloads(engine);
        assert_eq!(writes(&start).shell, Some(Shell::Started), "{engine}");
        assert_eq!(writes(&end).shell, Some(Shell::Ended), "{engine}");
        let shelled = call(&work, || put(&work, "b.txt", "after the shell\n"));
        assert_eq!(
            shelled,
            Texts::from([(
                "b.txt".to_owned(),
                (
                    Some("seed of b.txt\n".to_owned()),
                    Some("after the shell\n".to_owned())
                )
            )]),
            "{engine} shell call"
        );
    }
}
