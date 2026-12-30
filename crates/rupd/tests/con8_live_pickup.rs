use crate::child_run::{BOUND, Run};
use crate::door_writes::mode_engines::FAKE_TUI;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn prepare(dir: &Path) {
    let agy = dir.join("agy");
    std::fs::write(&agy, FAKE_TUI).unwrap();
    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
    std::fs::write(dir.join("order-submit"), "accept").unwrap();
}

async fn live_agent(run: &Run) -> Value {
    let id = run
        .user
        .request(
            "agent.spawn",
            json!({"name": "a", "cwd": run.dir.path(), "engine": "claude-code", "model": "opus",
                "order": {"kind": "work", "title": "Migrate", "ask": "migrate", "done": "migrated", "limits": ["none"]}}),
        )
        .await
        .unwrap()["id"]
        .clone();
    let seen = async {
        loop {
            let tree = run.user.request("rail.tree", ()).await.unwrap();
            let row = tree.as_array().unwrap().iter().find(|n| n["id"] == id);
            if row.is_some_and(|n| n["has_conversation"] == true && n["status"]["kind"] == "idle") {
                break;
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(BOUND, seen).await.unwrap();
    id
}

async fn status(run: &Run, id: &Value) -> Value {
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let row = tree.as_array().unwrap().iter().find(|n| n["id"] == *id);
    row.map_or(Value::Null, |n| n["status"]["kind"].clone())
}

async fn launched(run: &Run) -> String {
    let path = run.dir.path().join("agy-launches.jsonl");
    let seen = async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&path)
                && !text.trim().is_empty()
            {
                return text;
            }
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(BOUND, seen).await.unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn con8_a_live_pickup_on_a_named_engine_briefs_from_state_before_the_stop() {
    let run = Run::start_with(prepare).await;
    let id = live_agent(&run).await;
    run.user
        .request(
            "todo.create",
            json!({"title": "finish the migration", "owner": {"kind": "agent", "id": id, "parent": null}}),
        )
        .await
        .unwrap();
    run.user
        .request(
            "agent.pickUp",
            json!({"id": id, "scope": null, "engine": "agy"}),
        )
        .await
        .unwrap();
    assert!(launched(&run).await.contains("finish the migration"));
    assert_ne!(status(&run, &id).await, json!("idle"));
}

#[tokio::test(flavor = "multi_thread")]
async fn con8_a_live_pickup_with_a_note_carries_the_note() {
    let run = Run::start_with(prepare).await;
    let id = live_agent(&run).await;
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{}", id.as_str().unwrap()), "text": "resume at step nine"}),
        )
        .await
        .unwrap();
    run.user
        .request(
            "agent.pickUp",
            json!({"id": id, "scope": null, "engine": "agy"}),
        )
        .await
        .unwrap();
    assert!(launched(&run).await.contains("resume at step nine"));
}

#[tokio::test(flavor = "multi_thread")]
async fn con8_an_unreadable_brief_leaves_a_live_agent_running() {
    let run = Run::start_with(prepare).await;
    let id = live_agent(&run).await;
    let refused = run
        .user
        .request(
            "agent.pickUp",
            json!({"id": id, "scope": null, "engine": "nope"}),
        )
        .await;
    assert!(refused.is_err());
    assert_eq!(status(&run, &id).await, json!("idle"));
}
