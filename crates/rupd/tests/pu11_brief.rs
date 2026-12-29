use crate::child_run;
use child_run::Run;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;

const WRAPPER: &str = r#"#!/usr/bin/env python3
import json, os, sys
here = os.path.dirname(os.path.realpath(__file__))
if sys.argv[1:2] == ['-p']:
    with open(here + '/p-calls.jsonl', 'a') as out:
        out.write(json.dumps(sys.argv[1:]) + '\n')
    sys.exit(1)
os.execv(here + '/claude-tty', [here + '/claude-tty'] + sys.argv[1:])
"#;

fn p_calls(run: &Run) -> usize {
    std::fs::read_to_string(run.dir.path().join("p-calls.jsonl")).map_or(0, |t| t.lines().count())
}

fn git(dir: &std::path::Path, args: &[&str]) {
    let out = std::process::Command::new("git")
        .args([
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "-c",
            "commit.gpgsign=false",
        ])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{args:?}: {out:?}");
}

async fn stopped() -> (Run, String) {
    stopped_with(None).await
}

async fn stopped_with(branch: Option<&str>) -> (Run, String) {
    let run = Run::start().await;
    let dir = run.dir.path();
    if branch.is_some() {
        git(dir, &["init", "-q", "-b", "main"]);
        std::fs::write(dir.join("tracked.txt"), "one\n").unwrap();
        git(dir, &["add", "tracked.txt"]);
        git(dir, &["commit", "-q", "-m", "base"]);
    }
    std::fs::rename(dir.join("claude"), dir.join("claude-tty")).unwrap();
    std::fs::write(dir.join("claude"), WRAPPER).unwrap();
    std::fs::set_permissions(dir.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let a = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":dir,"parent":null,"worktree":branch.map(|b| json!({"branch": b})),
                "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.user
        .request("agent.stop", json!({"id": a}))
        .await
        .unwrap();
    (run, a)
}

async fn first_prompt(run: &Run, id: &str) -> String {
    run.user
        .request("agent.spawnPrompt", json!({"id": id}))
        .await
        .unwrap()
        .to_string()
}

async fn pick_up(run: &Run, a: &str) -> Value {
    run.user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap()
}

#[tokio::test]
async fn pu11_a_missing_note_is_picked_up_with_no_claude_p_call() {
    let (run, a) = stopped().await;
    let b = pick_up(&run, &a).await;
    assert_ne!(b["id"], json!(a));
    assert_eq!(p_calls(&run), 0);
    let pad = run
        .user
        .request("pad.read", json!({"name": format!("note-{a}")}))
        .await;
    assert!(pad.is_err(), "no Pad is written for the brief");
}

#[tokio::test]
async fn pu11_the_brief_holds_the_work_order_open_todos_pads_and_unread_messages() {
    let (run, a) = stopped().await;
    let todo = run
        .user
        .request("todo.create", json!({"title":"run migration 7","owner":a}))
        .await
        .unwrap();
    let done = run
        .user
        .request("todo.create", json!({"title":"already finished","owner":a}))
        .await
        .unwrap();
    run.user
        .request("todo.complete", json!({"id": done["id"]}))
        .await
        .unwrap();
    run.user
        .request("pad.create", json!({"name":"plan-a","text":"x"}))
        .await
        .unwrap();
    run.user
        .request(
            "message.send",
            json!({"to": a, "kind":"note","body":"use the staging copy"}),
        )
        .await
        .unwrap();
    let b = pick_up(&run, &a).await;
    let prompt = first_prompt(&run, b["id"].as_str().unwrap()).await;
    let order = [
        "migrate the data",
        "run migration 7",
        "use the staging copy",
    ];
    let at: Vec<usize> = order.iter().map(|t| prompt.find(t).unwrap()).collect();
    assert!(at.windows(2).all(|w| w[0] < w[1]), "{prompt}");
    assert!(prompt.contains("Work order") && prompt.contains("Unread Messages"));
    assert!(!prompt.contains("already finished"), "{prompt}");
    assert!(todo["id"].is_number());
    assert_eq!(p_calls(&run), 0);
}

#[tokio::test]
async fn pu11_a_brief_over_32_kb_is_cut_and_names_what_it_left() {
    let (run, a) = stopped().await;
    for n in 0..400 {
        run.user
            .request(
                "todo.create",
                json!({"title": format!("{n} {}", "é".repeat(100)), "owner": a}),
            )
            .await
            .unwrap();
    }
    let b = pick_up(&run, &a).await;
    let prompt = first_prompt(&run, b["id"].as_str().unwrap()).await;
    assert!(prompt.contains("cut here"), "{prompt}");
    assert!(prompt.contains("Todo store"), "{prompt}");
}

#[tokio::test]
async fn pu11_the_brief_names_no_cost_or_token_count() {
    let (run, a) = stopped().await;
    let b = pick_up(&run, &a).await;
    let prompt = first_prompt(&run, b["id"].as_str().unwrap())
        .await
        .to_lowercase();
    assert!(!prompt.contains("token") && !prompt.contains('$') && !prompt.contains("cost"));
}

#[tokio::test]
async fn pu11_an_existing_note_is_used_unchanged_and_builds_no_brief() {
    let (run, a) = stopped().await;
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{a}"), "text": "Next step: run the migration"}),
        )
        .await
        .unwrap();
    let b = pick_up(&run, &a).await;
    let prompt = first_prompt(&run, b["id"].as_str().unwrap()).await;
    assert!(prompt.contains("Next step: run the migration"));
    assert!(!prompt.contains("## Work order"), "{prompt}");
}

#[tokio::test]
async fn pu11_a_missing_conversation_still_starts_a_fresh_agent() {
    let (run, a) = stopped().await;
    let _ = std::fs::remove_dir_all(run.dir.path().join("config/projects"));
    let b = pick_up(&run, &a).await;
    assert_ne!(b["id"], json!(a));
    assert_eq!(p_calls(&run), 0);
}

#[tokio::test]
async fn pu11_the_brief_holds_the_git_diff_stat_and_a_failed_git_leaves_it_out() {
    let (run, a) = stopped_with(Some("job")).await;
    let tree = run
        .user
        .request("rail.tree", Value::Null)
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == json!(a))
        .unwrap()["worktree"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    let tree = std::path::PathBuf::from(tree);
    std::fs::write(tree.join("tracked.txt"), "one\ntwo\n").unwrap();
    let b = pick_up(&run, &a).await;
    let prompt = first_prompt(&run, b["id"].as_str().unwrap()).await;
    let section = prompt.find("Changed files").expect(&prompt);
    assert!(prompt[section..].contains("tracked.txt"), "{prompt}");
    assert!(
        prompt.find("migrate the data").unwrap() < section,
        "{prompt}"
    );

    let (run, a) = stopped().await;
    let b = pick_up(&run, &a).await;
    let prompt = first_prompt(&run, b["id"].as_str().unwrap()).await;
    assert!(!prompt.contains("Changed files"), "{prompt}");
    assert_eq!(p_calls(&run), 0);
}
