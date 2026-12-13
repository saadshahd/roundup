#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/child_run.rs"]
mod child_run;
#[allow(dead_code)]
#[path = "support/door_terminals.rs"]
mod door_terminals;
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use child_run::Run;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

const SESSION: &str = "00000000-0000-4000-8000-000000000006";

const WRAPPER: &str = r#"#!/usr/bin/env python3
import json, os, sys
here = os.path.dirname(os.path.realpath(__file__))
if sys.argv[1:2] == ['-p']:
    stdin = sys.stdin.read()
    with open(here + '/haiku-calls.jsonl', 'a') as out:
        out.write(json.dumps({'argv': sys.argv[1:], 'stdin': stdin}) + '\n')
    if os.path.isfile(here + '/haiku-mode'):
        sys.stderr.write('haiku is down\n'); sys.exit(1)
    print(json.dumps({'structured_output': {
        'stopped_at': 'halfway through the migration',
        'next_step': 'run migration 7',
        'open_questions': ['which database'],
        'decisions': [{'text': 'use sqlite', 'why': 'the owner has no server'}],
    }}))
    sys.exit(0)
os.execv(here + '/claude-tty', [here + '/claude-tty'] + sys.argv[1:])
"#;

fn calls(run: &Run) -> Vec<Value> {
    std::fs::read_to_string(run.dir.path().join("haiku-calls.jsonl"))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn save_conversation(run: &Run, text: &str) {
    let project = run.dir.path().join("config/projects/-fixture");
    std::fs::create_dir_all(&project).unwrap();
    let record = |kind: &str, text: &str| {
        json!({"type": kind, "sessionId": SESSION, "cwd": run.dir.path(),
            "message": {"role": kind, "content": text}})
        .to_string()
    };
    let body = format!("{}\n{}\n", record("user", text), record("assistant", "ok"));
    std::fs::write(project.join(format!("{SESSION}.jsonl")), body).unwrap();
}

async fn stopped_without_note() -> (Run, String) {
    let run = Run::start().await;
    let dir: &Path = run.dir.path();
    std::fs::rename(dir.join("claude"), dir.join("claude-tty")).unwrap();
    std::fs::write(dir.join("claude"), WRAPPER).unwrap();
    std::fs::set_permissions(dir.join("claude"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let bundled = std::process::Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/sidecar/bundle.sh"))
        .arg(dir.join("unused-sidecar"))
        .arg("--local-node")
        .status()
        .unwrap();
    assert!(bundled.success());
    save_conversation(&run, "migrate the data to sqlite");
    let node = run
        .user
        .request(
            "agent.spawn",
            json!({"name":"worker","cwd":run.dir.path(),"parent":null,
                "order":{"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
        )
        .await
        .unwrap();
    let a = node["id"].as_str().unwrap().to_owned();
    tokio::time::timeout(child_run::BOUND, async {
        loop {
            let screen = run
                .user
                .request(
                    "terminal.read",
                    json!({"id": node["terminal_id"], "after": 0}),
                )
                .await
                .unwrap()["text"]
                .as_str()
                .unwrap()
                .to_owned();
            if screen.contains("READY") {
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    rupd_harness::spool_drained(run.dir.path()).await;
    run.user
        .request("agent.stop", json!({"id": a}))
        .await
        .unwrap();
    (run, a)
}

async fn pad(run: &Run, name: &str) -> Option<Value> {
    run.user
        .request("pad.read", json!({"name": name}))
        .await
        .ok()
}

#[tokio::test]
async fn pu6_an_agent_with_no_note_gets_one_from_haiku_then_is_picked_up() {
    let (run, a) = stopped_without_note().await;
    let b = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    let b_id = b["id"].as_str().unwrap();
    assert_ne!(b_id, a);
    let note = pad(&run, &format!("note-{a}")).await.unwrap();
    let text = note["text"].as_str().unwrap();
    assert!(text.contains("run migration 7"), "{text}");
    let prompt = run
        .user
        .request("agent.spawnPrompt", json!({"id": b_id}))
        .await
        .unwrap()
        .to_string();
    assert!(prompt.contains("run migration 7"), "{prompt}");
    let seen = calls(&run);
    assert_eq!(seen.len(), 1, "{seen:?}");
    assert!(
        seen[0]["stdin"]
            .as_str()
            .unwrap()
            .contains("migrate the data to sqlite"),
        "Haiku reads the saved conversation"
    );
}

#[tokio::test]
async fn pu6_every_decision_from_haiku_is_working() {
    let (run, a) = stopped_without_note().await;
    run.user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    let note = pad(&run, &format!("note-{a}")).await.unwrap();
    let text = note["text"].as_str().unwrap();
    assert!(text.contains("working: use sqlite"), "{text}");
    assert!(!text.contains("settled"), "{text}");
}

#[tokio::test]
async fn pu6_a_missing_conversation_starts_nothing() {
    let (run, a) = stopped_without_note().await;
    std::fs::remove_dir_all(run.dir.path().join("config/projects")).unwrap();
    let err = run
        .user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap_err();
    assert!(!err.message.is_empty());
    assert!(calls(&run).is_empty());
    assert!(pad(&run, &format!("note-{a}")).await.is_none());
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let agents: Vec<_> = tree
        .as_array()
        .unwrap()
        .iter()
        .filter(|n| n["id"] == a)
        .collect();
    assert_eq!(agents.len(), 1);
    assert_eq!(agents[0]["can_resume"], json!(true));
}

#[tokio::test]
async fn pu6_a_failed_haiku_call_starts_nothing_and_a_pickup_later_asks_again() {
    let (run, a) = stopped_without_note().await;
    std::fs::write(run.dir.path().join("haiku-mode"), "fail").unwrap();
    let before = run
        .user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .len();
    run.user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap_err();
    assert!(pad(&run, &format!("note-{a}")).await.is_none());
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    assert_eq!(tree.as_array().unwrap().len(), before);
    std::fs::remove_file(run.dir.path().join("haiku-mode")).unwrap();
    run.user
        .request("agent.pickUp", json!({"id": a}))
        .await
        .unwrap();
    assert_eq!(calls(&run).len(), 2, "a later pickup asks again");
}
