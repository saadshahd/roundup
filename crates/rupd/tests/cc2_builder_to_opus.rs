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

use child_run::{BOUND, Run};
use rpc::Client;
use serde_json::{Value, json};
use std::os::unix::fs::PermissionsExt;
use std::path::Path;

fn script(path: &Path, body: &str) {
    std::fs::write(path, body).unwrap();
    std::fs::set_permissions(path, std::fs::Permissions::from_mode(0o755)).unwrap();
}

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn forge(dir: &Path) {
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(
        dir,
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "-m",
            "seed",
        ],
    );
    git(
        dir,
        &[
            "remote",
            "add",
            "origin",
            "https://github.com/acme/widgets.git",
        ],
    );
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    script(
        &bin.join("gh"),
        r#"#!/bin/sh
for ep; do :; done
pull="{\"number\":23,\"state\":\"open\",\"draft\":false,\"html_url\":\"https://github.com/acme/widgets/pull/23\",\"head\":{\"ref\":\"work\",\"sha\":\"$(git rev-parse HEAD)\"},\"base\":{\"ref\":\"main\",\"sha\":\"0\"},\"auto_merge\":null,\"mergeable\":true}"
case "$ep" in
*"/pulls?"*) body="[$pull]" ;;
*/pulls/*) body="$pull" ;;
*/check-runs*) body='{"check_runs":[{"id":1,"name":"check","status":"completed","conclusion":"failure"},{"id":2,"name":"rules","status":"completed","conclusion":"success"}]}' ;;
*/status) body='{"statuses":[]}' ;;
*/rules/branches/*) body='[{"type":"required_status_checks","parameters":{"required_status_checks":[{"context":"check"},{"context":"rules"}]}}]' ;;
esac
printf 'HTTP/2.0 200 OK\n\n%s' "$body"
"#,
    );
}

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", ())
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn model_of(run: &Run, id: &str) -> Option<String> {
    tree(run)
        .await
        .iter()
        .find(|node| node["id"] == id)
        .and_then(|node| node["model"].as_str().map(str::to_owned))
}

fn launches(worktree: &Path, id: &str) -> Vec<Value> {
    let all: Vec<Value> = std::fs::read_to_string(worktree.join(format!("launches-{id}.jsonl")))
        .unwrap_or_default()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect();
    all
}

fn model_flag(launch: &Value) -> Option<String> {
    let argv = launch["argv"].as_array().unwrap();
    let at = argv.iter().position(|arg| arg == "--model")?;
    argv[at + 1].as_str().map(str::to_owned)
}

async fn spawn_from_door(run: &Run, extra: Value) -> Value {
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let mut params = json!({"name":"builder","cwd":run.dir.path(),"role":"job"});
    params
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    caller.request("agent.spawn", params).await.unwrap()
}

async fn failed_check_moves_to_opus_once(spawn_engine: Option<&str>) {
    let run = Run::start_with(forge).await;
    run.user
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let mut params = json!({"name":"builder","cwd":run.dir.path(),"role":"job"});
    if let Some(engine) = spawn_engine {
        params["engine"] = json!(engine);
    }
    let node = caller.request("agent.spawn", params).await.unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    tokio::time::timeout(BOUND, async {
        while model_of(&run, &id).await.as_deref() != Some("opus") {
            run.user
                .request("agent.worktreeState", json!({"id":id}))
                .await
                .unwrap();
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Builder moves to Opus");
    for _ in 0..5 {
        run.user
            .request("agent.worktreeState", json!({"id":id}))
            .await
            .unwrap();
    }
    let started = launches(Path::new(node["worktree"]["path"].as_str().unwrap()), &id);
    let models: Vec<_> = started.iter().map(model_flag).collect();
    assert_eq!(
        models,
        [Some("sonnet".to_owned()), Some("opus".to_owned())],
        "one restart, on Opus"
    );
    for launch in &started {
        let argv = launch["argv"].as_array().unwrap();
        let at = argv.iter().position(|arg| arg == "--effort").unwrap();
        assert_eq!(argv[at + 1], "medium");
    }
    assert_eq!(model_of(&run, &id).await.as_deref(), Some("opus"));
}

#[tokio::test]
async fn cc2_a_failed_check_moves_a_builder_to_opus_once() {
    failed_check_moves_to_opus_once(Some("claude-code")).await;
}

#[tokio::test]
async fn ar11_a_builder_routed_on_automatic_moves_to_opus_once_when_a_check_fails() {
    failed_check_moves_to_opus_once(None).await;
}

#[tokio::test]
async fn ar11_a_builder_routed_on_automatic_starts_on_sonnet() {
    let run = Run::start_with(forge).await;
    let node = spawn_from_door(&run, json!({})).await;
    let id = node["id"].as_str().unwrap();
    assert_eq!(model_of(&run, id).await.as_deref(), Some("sonnet"));
}

#[tokio::test]
async fn ar11_a_door_routed_on_automatic_is_not_started_on_haiku() {
    let run = Run::start_with(forge).await;
    let door = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap();
    let id = door["id"].as_str().unwrap();
    run.user
        .request("rail.startDoor", json!({"id":id}))
        .await
        .unwrap();
    assert_eq!(model_of(&run, id).await, None);
}

#[tokio::test]
async fn ar11_a_start_naming_a_model_is_not_overridden_by_the_default() {
    let run = Run::start_with(forge).await;
    let node = spawn_from_door(&run, json!({"model":"opus"})).await;
    let id = node["id"].as_str().unwrap();
    assert_eq!(model_of(&run, id).await.as_deref(), Some("opus"));
}
