use std::path::Path;

use agents::worktree::Git;
use serde_json::{Value, json};

use crate::common::Fixture;

fn put(dir: &Path, name: &str, text: &str) {
    let path = dir.join(name);
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(path, text).unwrap();
}

async fn signal(f: &Fixture, id: &str, payload: Value) {
    let attempt = f.attempt(id).await;
    f.call(
        "agent.signal",
        json!({"id": id, "attempt": attempt, "payload": agents::cut_payload(&payload)}),
    )
    .await
    .unwrap();
}

fn claude_write(path: &Path) -> Value {
    json!({
        "hook_event_name": "PostToolUse",
        "tool_name": "Write",
        "tool_input": { "file_path": path },
    })
}

fn claude_bash(event: &str) -> Value {
    json!({
        "hook_event_name": event,
        "tool_name": "Bash",
        "tool_input": { "command": "npx prettier --write ." },
    })
}

fn opencode_edit(directory: &Path, path: &str) -> Value {
    json!({
        "type": "tool.execute.after",
        "tool": "edit",
        "status": "completed",
        "directory": directory,
        "path": path,
        "files": [path],
    })
}

async fn owned(f: &Fixture, id: &str) -> Vec<String> {
    let owned = f
        .call("agent.ownedChanges", json!({"id": id}))
        .await
        .unwrap();
    let mut files: Vec<String> = owned["groups"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|group| group["files"].as_array().unwrap().iter())
        .map(|file| file["path"].as_str().unwrap().to_owned())
        .collect();
    files.sort();
    files
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scw1_two_agents_in_one_checkout_each_list_only_their_own_writes() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let work = std::fs::canonicalize(f.dir.path()).unwrap();
    let claude = f.spawn(None, None).await.unwrap().base.id;
    let opencode = f.spawn(None, None).await.unwrap().base.id;

    put(&work, "hand.txt", "the user's own edit\n");
    put(&work, "claude.txt", "c\n");
    signal(&f, &claude, claude_write(&work.join("claude.txt"))).await;
    put(&work, "opencode.txt", "o\n");
    signal(&f, &opencode, opencode_edit(&work, "opencode.txt")).await;
    put(&work, "both.txt", "both\n");
    signal(&f, &claude, claude_write(&work.join("both.txt"))).await;
    signal(&f, &opencode, opencode_edit(&work, "both.txt")).await;

    signal(&f, &claude, claude_bash("PreToolUse")).await;
    put(&work, "formatted.txt", "by the shell\n");
    put(&work, "during.txt", "o\n");
    signal(&f, &opencode, opencode_edit(&work, "during.txt")).await;
    signal(&f, &claude, claude_bash("PostToolUse")).await;

    assert_eq!(
        owned(&f, &claude).await,
        ["both.txt", "claude.txt", "formatted.txt"]
    );
    assert_eq!(
        owned(&f, &opencode).await,
        ["both.txt", "during.txt", "opencode.txt"]
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scw2_a_shell_call_alone_owns_every_file_it_changed() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let work = std::fs::canonicalize(f.dir.path()).unwrap();
    let claude = f.spawn(None, None).await.unwrap().base.id;
    let _idle = f.spawn(None, None).await.unwrap().base.id;
    put(&work, "README.md", "the user's own edit before the call\n");

    signal(&f, &claude, claude_bash("PreToolUse")).await;
    let names: Vec<String> = (0..40).map(|n| format!("src/f{n:02}.ts")).collect();
    for name in &names {
        put(&work, name, "formatted\n");
    }
    signal(&f, &claude, claude_bash("PostToolUse")).await;

    assert_eq!(owned(&f, &claude).await, names);
}

fn codex_patch(work: &Path, name: &str) -> Value {
    json!({
        "hook_event_name": "PostToolUse",
        "turn_id": "t1",
        "cwd": work,
        "tool_name": "apply_patch",
        "tool_input": { "command": format!("*** Begin Patch\n*** Add File: {name}\n+x\n*** End Patch") },
    })
}

fn codex_bash(work: &Path, event: &str) -> Value {
    json!({
        "hook_event_name": event,
        "turn_id": "t1",
        "cwd": work,
        "tool_name": "Bash",
        "tool_input": { "command": "echo x > shell.txt" },
    })
}

fn agy_call(work: &Path, event: &str, name: &str, path: Option<&Path>) -> Value {
    json!({
        "hookEventName": event,
        "cwd": work,
        "toolCall": { "name": name, "args": { "Path": path }, "id": "call_1" },
    })
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scw3_a_codex_agent_lists_only_its_own_writes() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let work = std::fs::canonicalize(f.dir.path()).unwrap();
    let codex = f.spawn(None, None).await.unwrap().base.id;
    let claude = f.spawn(None, None).await.unwrap().base.id;

    put(&work, "hand.txt", "the user's own edit\n");
    put(&work, "claude.txt", "c\n");
    signal(&f, &claude, claude_write(&work.join("claude.txt"))).await;
    put(&work, "notes/new.md", "n\n");
    signal(&f, &codex, codex_patch(&work, "notes/new.md")).await;
    signal(&f, &codex, codex_bash(&work, "PreToolUse")).await;
    put(&work, "shell.txt", "x\n");
    signal(&f, &codex, codex_bash(&work, "PostToolUse")).await;

    assert_eq!(owned(&f, &codex).await, ["notes/new.md", "shell.txt"]);
    assert_eq!(owned(&f, &claude).await, ["claude.txt"]);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn scw4_an_agy_agent_lists_only_its_own_writes() {
    let f = Fixture::in_git_project("sleep 30", Git::from_env());
    let work = std::fs::canonicalize(f.dir.path()).unwrap();
    let agy = f.spawn(None, None).await.unwrap().base.id;
    let claude = f.spawn(None, None).await.unwrap().base.id;

    put(&work, "hand.txt", "the user's own edit\n");
    put(&work, "claude.txt", "c\n");
    signal(&f, &claude, claude_write(&work.join("claude.txt"))).await;
    put(&work, "notes/new.md", "n\n");
    let path = work.join("notes/new.md");
    signal(
        &f,
        &agy,
        agy_call(&work, "PostToolUse", "write_file", Some(&path)),
    )
    .await;
    signal(&f, &agy, agy_call(&work, "PreToolUse", "run_command", None)).await;
    put(&work, "shell.txt", "x\n");
    signal(
        &f,
        &agy,
        agy_call(&work, "PostToolUse", "run_command", None),
    )
    .await;

    assert_eq!(owned(&f, &agy).await, ["notes/new.md", "shell.txt"]);
    assert_eq!(owned(&f, &claude).await, ["claude.txt"]);
}
