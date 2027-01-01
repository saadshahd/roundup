use crate::child_run::{BOUND, Run};
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;

const FAKE_AGY: &str = r#"#!/bin/sh
log="$(dirname "$0")/agy-argv.txt"
{ cat "$log" 2>/dev/null; echo "$@"; } > "$log.new"
mv "$log.new" "$log"
sleep 30
"#;
const PARKED: &str = "00000000-0000-4000-8000-000000000006";

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn until(run: &Run, what: &str, ready: impl Fn(&[Value]) -> bool) {
    tokio::time::timeout(BOUND, async {
        loop {
            if ready(&tree(run).await) {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("{what}"));
}

async fn parked_door(run: &Run, name: &str) -> String {
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name": name}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.user
        .request("rail.startDoor", json!({"id": door, "prompt": "wait"}))
        .await
        .unwrap();
    until(run, "the Door's conversation", |nodes| {
        nodes
            .iter()
            .any(|n| n["id"] == json!(door) && n["has_conversation"] == true)
    })
    .await;
    run.user
        .request("agent.stop", json!({"id": door}))
        .await
        .unwrap();
    until(run, "a parked Door", |nodes| {
        nodes
            .iter()
            .any(|n| n["id"] == json!(door) && n["can_resume"] == true)
    })
    .await;
    door
}

fn fake_agy(run: &Run) {
    let agy = run.dir.path().join("agy");
    std::fs::write(&agy, FAKE_AGY).unwrap();
    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
}

async fn agy_argv(run: &Run) -> String {
    let log = run.dir.path().join("agy-argv.txt");
    tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&log)
                && text.contains("pick up work")
            {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("agy argv: {:?}", std::fs::read_to_string(&log)))
}

fn begin(run: &Run, method: &'static str, params: Value) {
    let user = std::sync::Arc::clone(&run.user);
    tokio::spawn(async move { user.request(method, params).await });
}

async fn node(run: &Run, id: &str) -> Value {
    tree(run)
        .await
        .into_iter()
        .find(|n| n["id"] == json!(id))
        .unwrap()
}

#[tokio::test]
async fn pu13_a_door_switched_to_another_engine_starts_fresh_without_resume() {
    let run = Run::start().await;
    fake_agy(&run);
    let door = parked_door(&run, "Ship").await;
    run.user
        .request(
            "todo.create",
            json!({"title":"run migration 7","owner":door}),
        )
        .await
        .unwrap();

    begin(&run, "rail.startDoor", json!({"id": door, "engine": "agy"}));
    let argv = agy_argv(&run).await;
    assert!(!argv.contains("--resume"), "{argv}");
    assert!(!argv.contains(PARKED), "{argv}");
    assert_eq!(node(&run, &door).await["engine"], json!("agy"));

    let by_pickup = parked_door(&run, "Docs").await;
    begin(
        &run,
        "agent.pickUp",
        json!({"id": by_pickup, "engine": "agy"}),
    );
    until(&run, "the switched Door", |nodes| {
        nodes
            .iter()
            .any(|n| n["id"] == json!(by_pickup) && n["engine"] == json!("agy"))
    })
    .await;
    assert_eq!(node(&run, &by_pickup).await["id"], json!(by_pickup));
}

#[tokio::test]
async fn pu13_the_switched_door_keeps_its_id_todos_pads_and_unread_messages() {
    let run = Run::start().await;
    fake_agy(&run);
    let door = parked_door(&run, "Ship").await;
    run.user
        .request(
            "todo.create",
            json!({"title":"run migration 7","owner":door}),
        )
        .await
        .unwrap();
    run.user
        .request("pad.create", json!({"name":"plan-ship","text":"x"}))
        .await
        .unwrap();
    run.user
        .request(
            "message.send",
            json!({"to": door, "kind":"note","body":"use the staging copy"}),
        )
        .await
        .unwrap();
    let position: Vec<Value> = tree(&run).await.iter().map(|n| n["id"].clone()).collect();
    let unread = run
        .user
        .request("message.list", json!({"to": door}))
        .await
        .unwrap();

    begin(&run, "rail.startDoor", json!({"id": door, "engine": "agy"}));
    let argv = agy_argv(&run).await;

    let after: Vec<Value> = tree(&run).await.iter().map(|n| n["id"].clone()).collect();
    assert_eq!(after, position);
    let todos = run.user.request("todo.list", json!({})).await.unwrap();
    assert!(todos.to_string().contains("run migration 7"), "{todos}");
    let pads = run.user.request("pad.list", json!({})).await.unwrap();
    assert!(pads.to_string().contains("plan-ship"), "{pads}");
    let now = run
        .user
        .request("message.list", json!({"to": door}))
        .await
        .unwrap();
    assert_eq!(now[0]["id"], unread[0]["id"]);
    assert_eq!(now[0]["status"], unread[0]["status"]);
    assert!(!argv.contains("use the staging copy"), "{argv}");
}

#[tokio::test]
async fn pu13_the_switched_door_first_prompt_is_the_brief_and_carries_no_model() {
    let run = Run::start().await;
    fake_agy(&run);
    let door = parked_door(&run, "Ship").await;
    run.user
        .request(
            "todo.create",
            json!({"title":"run migration 7","owner":door}),
        )
        .await
        .unwrap();

    begin(&run, "rail.startDoor", json!({"id": door, "engine": "agy"}));
    let argv = agy_argv(&run).await;
    assert!(argv.contains("Brief built from roundup's state"), "{argv}");
    assert!(argv.contains("run migration 7"), "{argv}");
    assert!(!argv.contains("--model"), "{argv}");
    assert_eq!(node(&run, &door).await["model"], Value::Null);

    let noted = parked_door(&run, "Docs").await;
    run.user
        .request(
            "pad.create",
            json!({"name": format!("note-{noted}"), "text": "Next step: ship the docs"}),
        )
        .await
        .unwrap();
    begin(
        &run,
        "rail.startDoor",
        json!({"id": noted, "engine": "agy"}),
    );
    let argv = tokio::time::timeout(BOUND, async {
        loop {
            let text = std::fs::read_to_string(run.dir.path().join("agy-argv.txt")).unwrap();
            if text.contains("Next step: ship the docs") {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();
    assert!(!argv.lines().last().unwrap().contains("It left no note"));
}

#[tokio::test]
async fn pu13_a_door_pickup_without_an_engine_is_still_refused() {
    let run = Run::start().await;
    let door = parked_door(&run, "Ship").await;

    let err = run
        .user
        .request("agent.pickUp", json!({"id": door}))
        .await
        .unwrap_err();

    assert_eq!(err.code, rpc::code::CONFLICT);
    assert!(err.message.contains("is a Door: nothing to pick up"));
}

#[tokio::test]
async fn pu13_an_unavailable_engine_leaves_the_parked_conversation() {
    let run = Run::start().await;
    let door = parked_door(&run, "Ship").await;

    let start = run
        .user
        .request("rail.startDoor", json!({"id": door, "engine": "nope"}))
        .await;
    let pickup = run
        .user
        .request("agent.pickUp", json!({"id": door, "engine": "nope"}))
        .await;

    assert!(start.is_err() && pickup.is_err());
    let kept = node(&run, &door).await;
    assert_eq!(kept["can_resume"], json!(true));
    assert_eq!(kept["engine"], json!("claude-code"));
    assert!(!run.dir.path().join("agy-argv.txt").exists());
}

#[tokio::test]
async fn pu13_a_same_engine_door_still_resumes() {
    let run = Run::start().await;
    let door = parked_door(&run, "Ship").await;
    let launches = run.dir.path().join(format!("launches-{door}.jsonl"));

    begin(
        &run,
        "rail.startDoor",
        json!({"id": door, "engine": "claude-code"}),
    );
    let argv = tokio::time::timeout(BOUND, async {
        loop {
            let text = std::fs::read_to_string(&launches).unwrap_or_default();
            if text.lines().count() > 1 {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .unwrap();

    assert!(argv.lines().last().unwrap().contains("--resume"), "{argv}");
}

async fn new_row(run: &Run, name: &str) -> String {
    run.user
        .request("rail.createWorkstream", json!({"name": name}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn agy_launch(run: &Run) -> String {
    let log = run.dir.path().join("agy-argv.txt");
    tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&log) {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("agy launched")
}

fn no_pickup_text(argv: &str) {
    assert!(!argv.contains("pick up work"), "{argv}");
    assert!(!argv.contains("Brief built from"), "{argv}");
}

#[tokio::test]
async fn pu14_a_row_that_never_ran_gets_no_pickup_text_on_another_engine() {
    let run = Run::start().await;
    fake_agy(&run);
    let door = new_row(&run, "Ship").await;

    begin(&run, "rail.startDoor", json!({"id": door, "engine": "agy"}));

    no_pickup_text(&agy_launch(&run).await);
    assert_eq!(node(&run, &door).await["engine"], json!("agy"));
}

#[tokio::test]
async fn pu14_a_door_with_nothing_to_pick_up_switches_to_a_fresh_start() {
    let run = Run::start().await;
    fake_agy(&run);
    let door = parked_door(&run, "Ship").await;

    begin(&run, "rail.startDoor", json!({"id": door, "engine": "agy"}));

    let argv = agy_launch(&run).await;
    no_pickup_text(&argv);
    assert!(!argv.contains(PARKED), "{argv}");
}

#[tokio::test]
async fn pu14_a_launch_that_held_no_conversation_gets_no_pickup_text() {
    let run = Run::start().await;
    fake_agy(&run);
    std::fs::write(run.dir.path().join("missing-session-start"), "").unwrap();
    let door = new_row(&run, "Ship").await;
    run.user
        .request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    run.user
        .request("agent.stop", json!({"id": door}))
        .await
        .unwrap();
    run.user
        .request(
            "todo.create",
            json!({"title":"run migration 7","owner":door}),
        )
        .await
        .unwrap();

    begin(&run, "rail.startDoor", json!({"id": door, "engine": "agy"}));

    no_pickup_text(&agy_launch(&run).await);
}

async fn stopped_worker(run: &Run, name: &str) -> String {
    let id = run
        .user
        .request(
            "agent.spawn",
            json!({"name": name, "cwd": run.dir.path(), "parent": null,
                "order": {"kind":"work","title":"Migrate","ask":"migrate the data","done":"it is migrated","limits":["no deploy"]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.user
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    id
}

async fn picked_up_prompt(run: &Run, id: &str) -> String {
    let fresh = run
        .user
        .request("agent.pickUp", json!({"id": id}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    std::fs::remove_file(run.dir.path().join("missing-session-start")).ok();
    let received = run.dir.path().join(format!("received-{fresh}.jsonl"));
    tokio::time::timeout(BOUND, async {
        loop {
            if let Ok(text) = std::fs::read_to_string(&received)
                && text.ends_with('\n')
            {
                return text;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the replacement received its first prompt")
}

#[tokio::test]
async fn pu14_a_worker_that_held_no_conversation_starts_on_its_work_order_alone() {
    let run = Run::start().await;
    std::fs::write(run.dir.path().join("missing-session-start"), "").unwrap();

    let bare = stopped_worker(&run, "bare").await;
    let prompt = picked_up_prompt(&run, &bare).await;
    assert!(prompt.contains("migrate the data"), "{prompt}");
    no_pickup_text(&prompt);

    std::fs::write(run.dir.path().join("missing-session-start"), "").unwrap();
    let written_to = stopped_worker(&run, "written-to").await;
    run.user
        .request(
            "message.send",
            json!({"to": written_to, "kind":"note","body":"use the staging copy"}),
        )
        .await
        .unwrap();
    let prompt = picked_up_prompt(&run, &written_to).await;
    assert!(prompt.contains("use the staging copy"), "{prompt}");
}
