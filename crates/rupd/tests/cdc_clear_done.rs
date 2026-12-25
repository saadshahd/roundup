use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use crate::clear_door::{BOUND, Run, git, reasons};
use crate::saved_work::{picture, unsaved_work, wait_gone};

async fn folder(run: &Run, id: &str) -> PathBuf {
    let node = run.node(id).await;
    PathBuf::from(node["worktree"]["path"].as_str().expect("a Worktree"))
}

fn commit(folder: &Path) {
    std::fs::write(folder.join("work.txt"), "not merged").unwrap();
    git(folder, &["add", "work.txt"]);
    git(folder, &["commit", "-q", "-m", "ahead"]);
}

async fn job(run: &Run, name: &str) -> String {
    let node = run
        .door_client
        .request(
            "agent.spawn",
            json!({"name": name, "cwd": run.dir.path(), "role": "job", "prompt": "Do it.",
                   "order": {"kind": "work", "ask": "Do it", "done": "Done", "limits": []}}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    run.turn(&id).await;
    id
}

async fn stop(run: &Run, id: &str) {
    run.door_client
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
}

async fn own_todo(run: &Run, id: &str) {
    run.call(
        "todo.create",
        json!({"title": "mine", "owner": {"kind": "agent", "id": id, "parent": run.door}}),
    )
    .await;
}

async fn busy(run: &Run, id: &str) {
    run.signal(
        id,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "go"}),
    )
    .await;
}

async fn user_call(run: &Run, preview: bool, agents: &[&str]) -> Value {
    run.call(
        "workstream.clear_finished",
        json!({"id": run.door, "agents": agents, "preview": preview}),
    )
    .await
}

fn goes(result: &Value) -> Vec<(String, Option<String>)> {
    result["cleared"]
        .as_array()
        .unwrap()
        .iter()
        .map(|item| {
            (
                item["name"].as_str().unwrap().to_owned(),
                item["reason"].as_str().map(str::to_owned),
            )
        })
        .collect()
}

fn pairs(items: &[(&str, &str)]) -> Vec<(String, String)> {
    items
        .iter()
        .map(|(name, reason)| ((*name).to_owned(), (*reason).to_owned()))
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn cdc1_unmerged_and_unreported_work_goes_with_its_reason() {
    let run = Run::start().await;
    let edited = run.agent("edited").await;
    std::fs::write(folder(&run, &edited).await.join("work.txt"), "new").unwrap();
    let ahead = run.agent("ahead").await;
    commit(&folder(&run, &ahead).await);
    let silent = job(&run, "silent").await;
    stop(&run, &silent).await;
    let agents = [edited.as_str(), ahead.as_str(), silent.as_str()];

    let preview = user_call(&run, true, &agents).await;
    assert_eq!(
        goes(&preview),
        [
            ("edited", "unlanded"),
            ("ahead", "unlanded"),
            ("silent", "unreported"),
        ]
        .map(|(name, reason)| (name.to_owned(), Some(reason.to_owned())))
    );
    assert!(reasons(&preview).is_empty(), "{preview}");
    user_call(&run, false, &agents).await;
    let rail = run.rail_ids().await;
    assert!(agents.iter().all(|id| !rail.contains(&(*id).to_owned())));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cdc2_the_users_clear_saves_the_work_and_restore_returns_it() {
    let run = Run::start().await;
    let project = run.removal_project().await;
    let id = run.agent("worker").await;
    let folder = folder(&run, &id).await;
    unsaved_work(&folder);
    let before = picture(&folder);

    let result = user_call(&run, false, &[&id]).await;
    wait_gone(std::slice::from_ref(&folder), BOUND).await;
    let operation = result["operation"].as_str().unwrap();
    run.call(
        "rail.restore",
        json!({"project": project, "operation": format!("{operation}-agents")}),
    )
    .await;

    assert!(run.rail_ids().await.contains(&id));
    assert_eq!(picture(&folder), before);
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn cdc3_a_held_agent_stays_and_the_doors_call_still_refuses_unmerged_work() {
    let run = Run::start().await;
    let asks = job(&run, "asks").await;
    run.asks(&asks).await;
    let works = job(&run, "works").await;
    busy(&run, &works).await;
    let owns = job(&run, "owns").await;
    own_todo(&run, &owns).await;
    let waits = job(&run, "waits").await;
    run.call("rail.tree", Value::Null).await;
    let waiter = rpc::Client::connect(&run.dir.path().join("rupd.sock"))
        .await
        .unwrap();
    waiter
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": waits, "parent": run.door}}),
        )
        .await
        .unwrap();
    waiter
        .request("agent.wake", json!({"ids": [works]}))
        .await
        .unwrap();
    let loose = run.agent("loose").await;
    commit(&folder(&run, &loose).await);

    let held = pairs(&[
        ("asks", "asking"),
        ("works", "not_finished"),
        ("owns", "open_todo"),
        ("waits", "waiting"),
    ]);
    for preview in [true, false] {
        let result = user_call(&run, preview, &[&asks, &works, &owns, &waits]).await;
        assert_eq!(reasons(&result), held);
    }
    let door = run.clear(&[&loose], &[]).await;
    assert_eq!(reasons(&door), pairs(&[("loose", "unlanded")]));
    run.finish().await;
}
