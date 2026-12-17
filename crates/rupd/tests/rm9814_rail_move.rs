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

use backon::{ConstantBuilder, Retryable};
use child_run::Run;
use rpc::{Client, RpcError};
use serde_json::{Value, json};
use std::path::Path;
use std::time::Duration;

fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

fn sidecar(dir: &Path) {
    let bundled = std::process::Command::new("bash")
        .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tools/sidecar/bundle.sh"))
        .arg(dir.join("unused-sidecar"))
        .arg("--local-node")
        .status()
        .unwrap();
    assert!(bundled.success());
}

fn repository(dir: &Path) {
    sidecar(dir);
    git(dir, &["init", "-q", "-b", "main"]);
    git(dir, &["add", "-A"]);
    git(dir, &["commit", "-q", "-m", "seed"]);
}

fn clone_of(source: &Path) -> impl FnOnce(&Path) + '_ {
    move |dir| {
        sidecar(dir);
        git(dir, &["init", "-q", "-b", "main"]);
        git(dir, &["fetch", "-q", source.to_str().unwrap(), "main"]);
        git(dir, &["reset", "-q", "--hard", "FETCH_HEAD"]);
    }
}

async fn tree(run: &Run) -> Vec<Value> {
    run.user
        .request("rail.tree", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

fn named<'a>(tree: &'a [Value], name: &str) -> Option<&'a Value> {
    tree.iter().find(|node| node["name"] == name)
}

async fn team(run: &Run, worktrees: bool) -> Value {
    run.user
        .request(
            "project.setWorktrees",
            json!({"on": worktrees, "check": null}),
        )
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
    for name in ["first", "second"] {
        caller
            .request(
                "agent.spawn",
                json!({"name":name,"cwd":run.dir.path(),"role":"job"}),
            )
            .await
            .unwrap();
    }
    transcript(run);
    let ready = || async {
        let nodes = tree(run).await;
        let saved = ["first", "second"]
            .iter()
            .all(|name| named(&nodes, name).is_some_and(|n| n["has_conversation"] == json!(true)));
        if saved { Ok(()) } else { Err("not yet") }
    };
    ready
        .retry(
            ConstantBuilder::default()
                .with_delay(Duration::from_millis(25))
                .with_max_times(600),
        )
        .await
        .expect("the saved conversations");
    door
}

const SESSION: &str = "00000000-0000-4000-8000-000000000006";

fn transcript(run: &Run) {
    let project = run.dir.path().join("config/projects/-fixture");
    std::fs::create_dir_all(&project).unwrap();
    let record = |kind: &str, text: &str| {
        json!({"type": kind, "sessionId": SESSION, "cwd": run.dir.path(),
            "message": {"role": kind, "content": text}})
        .to_string()
    };
    let body = format!("{}\n{}\n", record("user", "go"), record("assistant", "ok"));
    std::fs::write(project.join(format!("{SESSION}.jsonl")), body).unwrap();
}

async fn move_across(from: &Run, to: &Run, id: &str) -> Result<Value, RpcError> {
    let mut bundle = from
        .user
        .request("rail.moveToProject", json!({"id": id}))
        .await?;
    let mut seen = Vec::new();
    for node in bundle["nodes"].as_array_mut().unwrap() {
        let session = node["conversation"]["session"].clone();
        if !session.is_null() && seen.contains(&session) {
            node["conversation"] = Value::Null;
        }
        seen.push(session);
    }
    to.user.request("rail.moveFromProject", bundle).await
}

#[tokio::test]
async fn rm9814a_a_moved_workstream_and_children_leave_a_and_show_in_b() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    let before = tree(&a).await.len();

    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(moved["ids"].as_array().unwrap().len(), 3);
    assert_eq!(
        tree(&a).await.len(),
        before,
        "the source stays until removed"
    );

    a.user
        .request(
            "rail.remove",
            json!({"id": door["id"], "operation": "moved"}),
        )
        .await
        .unwrap();
    let in_b = tree(&b).await;
    let team = named(&in_b, "team").unwrap();
    let kids: Vec<&str> = in_b
        .iter()
        .filter(|node| node["parent"] == team["id"])
        .map(|node| node["name"].as_str().unwrap())
        .collect();
    assert_eq!(kids, ["first", "second"]);
    let left = tree(&a).await;
    assert!(named(&left, "team").is_none(), "{left:#?}");
}

#[tokio::test]
async fn rm9814b_a_moved_worktree_agent_gets_a_worktree_in_the_target() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(clone_of(a.dir.path())).await;
    let door = team(&a, true).await;
    let source = tree(&a).await;
    let old = named(&source, "first").unwrap()["worktree"]["path"]
        .as_str()
        .unwrap()
        .to_owned();
    std::fs::write(Path::new(&old).join("fresh.txt"), "unsaved").unwrap();
    b.user
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();

    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();

    assert_eq!(moved["notes"], json!([]));
    let in_b = tree(&b).await;
    let new = named(&in_b, "first").unwrap()["worktree"]["path"]
        .as_str()
        .unwrap();
    assert_ne!(new, old);
    assert_eq!(
        std::fs::read_to_string(Path::new(new).join("fresh.txt")).unwrap(),
        "unsaved"
    );
}

#[tokio::test]
async fn rm9814b_a_target_that_cannot_hold_a_worktree_says_why() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, true).await;
    b.user
        .request("project.setWorktrees", json!({"on": false, "check": null}))
        .await
        .unwrap();

    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();

    let notes = moved["notes"].as_array().unwrap();
    assert_eq!(notes.len(), 2);
    assert!(notes[0].as_str().unwrap().contains("this Project"));
    assert!(named(&tree(&b).await, "first").unwrap()["worktree"].is_null());
}

#[tokio::test]
async fn rm9814b_a_moved_running_agent_resumes_in_the_target_folder() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    let old_first = named(&tree(&a).await, "first").unwrap()["id"].clone();
    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    let first = moved["ids"]
        .as_array()
        .unwrap()
        .iter()
        .find(|id| id["from"] == old_first)
        .unwrap()["to"]
        .clone();

    let resumed = b
        .user
        .request("agent.resume", json!({"id": first}))
        .await
        .unwrap();

    assert!(resumed["terminal_id"].is_string());
    let started = std::fs::read_dir(b.dir.path()).unwrap().any(|entry| {
        entry
            .unwrap()
            .file_name()
            .to_string_lossy()
            .starts_with("launches-")
    });
    assert!(started, "the Agent was not launched in the target's folder");
}

fn worktrees(run: &Run) -> usize {
    let listed = std::process::Command::new("git")
        .current_dir(run.dir.path())
        .args(["worktree", "list", "--porcelain"])
        .output()
        .unwrap();
    String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter(|line| line.starts_with("worktree "))
        .count()
}

async fn door_in(run: &Run, name: &str) -> Client {
    let id = named(&tree(run).await, name).unwrap()["id"].clone();
    let caller = Client::connect(&run.daemon.socket).await.unwrap();
    caller
        .request("daemon.identify", json!({"actor":{"kind":"agent","id":id}}))
        .await
        .unwrap();
    caller
}

#[tokio::test]
async fn rm9814c_a_moved_door_spawns_in_the_target_project() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();

    let node = door_in(&b, "team")
        .await
        .request(
            "agent.spawn",
            json!({"name":"later","cwd":b.dir.path(),"role":"job"}),
        )
        .await
        .unwrap();

    assert_eq!(node["name"], "later");
}

#[tokio::test]
async fn rm9814c_a_moved_door_cannot_spawn_in_its_old_project() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    let before = tree(&b).await.len();

    let refused = door_in(&b, "team")
        .await
        .request(
            "agent.spawn",
            json!({"name":"later","cwd":a.dir.path(),"role":"job"}),
        )
        .await
        .unwrap_err();

    assert_eq!(refused.code, rpc::code::INVALID_PARAMS);
    assert!(
        refused
            .message
            .contains(&b.dir.path().display().to_string())
    );
    assert_eq!(tree(&b).await.len(), before);
}

#[tokio::test]
async fn rm9814e_a_failed_move_leaves_the_source_and_the_target_as_they_were() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(clone_of(a.dir.path())).await;
    b.user
        .request("project.setWorktrees", json!({"on": true, "check": null}))
        .await
        .unwrap();
    let door = team(&a, true).await;
    let id = door["id"].as_str().unwrap();
    let source = tree(&a).await;
    let target = tree(&b).await;
    let kept = worktrees(&b);
    let bundle = a
        .user
        .request("rail.moveToProject", json!({"id": id}))
        .await
        .unwrap();

    let mut broken_row = bundle.clone();
    broken_row["nodes"][1]["node"]["parent"] = json!("999999");
    let mut broken_conversation = bundle.clone();
    broken_conversation["nodes"][2]["conversation"] =
        json!({"session":"not-a-session","records":"{}\n","source":""});
    for broken in [broken_row, broken_conversation] {
        let failed = b.user.request("rail.moveFromProject", broken).await;
        assert!(failed.is_err());
        assert_eq!(tree(&b).await, target);
        assert_eq!(tree(&a).await, source);
        assert_eq!(worktrees(&b), kept);
    }
}

async fn call(run: &Run, method: &str, params: Value) -> Value {
    run.user.request(method, params).await.unwrap()
}

async fn seed(run: &Run, door: &Value) -> Value {
    let first = named(&tree(run).await, "first").unwrap()["id"].clone();
    let key = call(run, "daemon.ping", Value::Null).await["projectKey"]
        .as_str()
        .unwrap()
        .to_string();
    call(
        run,
        "agent.setOrder",
        json!({"id": door["id"], "order": {"kind":"work","ask":"ship it","limits":[]}}),
    )
    .await;
    let plan = call(
        run,
        "pad.create",
        json!({"name":"plan","text":"# Plan\nship"}),
    )
    .await;
    call(run, "pad.move", json!({"name":"plan","home":door["id"]})).await;
    let homed = call(run, "todo.create", json!({"title":"homed"})).await;
    call(
        run,
        "todo.move",
        json!({"id":homed["id"],"home":door["id"]}),
    )
    .await;
    call(
        run,
        "todo.comment",
        json!({"id":homed["id"],"body":"remember"}),
    )
    .await;
    call(
        run,
        "todo.addRef",
        json!({"id":homed["id"],"url":format!("roundup://pad/plan?project={key}#Plan")}),
    )
    .await;
    let owned = call(
        run,
        "todo.create",
        json!({"title":"owned","owner":{"kind":"agent","id":first,"parent":null}}),
    )
    .await;
    call(
        run,
        "todo.setBlockers",
        json!({"id":homed["id"],"blockers":[owned["id"]]}),
    )
    .await;
    json!({"plan": plan, "homed": homed, "owned": owned})
}

fn steady(mut nodes: Vec<Value>) -> Vec<Value> {
    for node in &mut nodes {
        node["inbox"] = Value::Null;
    }
    nodes
}

fn titled<'a>(list: &'a Value, title: &str) -> &'a Value {
    list.as_array()
        .unwrap()
        .iter()
        .find(|todo| todo["title"] == title)
        .unwrap_or_else(|| panic!("{title} in {list:#?}"))
}

#[tokio::test]
async fn rm9814d_todos_pads_and_order_read_from_the_target_after_a_move() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    seed(&a, &door).await;

    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(moved["stays"], json!([]));

    let in_b = tree(&b).await;
    let team_b = named(&in_b, "team").unwrap();
    let first_b = named(&in_b, "first").unwrap();
    assert_eq!(team_b["work"]["ask"], "ship it");
    let todos = call(&b, "todo.list", json!({})).await;
    let homed = titled(&todos, "homed");
    assert_eq!(homed["home"], team_b["id"]);
    assert_eq!(titled(&todos, "owned")["owner"]["id"], first_b["id"]);
    let comments = call(&b, "todo.comments", json!({"id": homed["id"]})).await;
    assert_eq!(comments[0]["body"], "remember");
    assert_eq!(homed["blockers"], json!([titled(&todos, "owned")["id"]]));
    let pad = call(&b, "pad.read", json!({"name":"plan"})).await;
    assert_eq!(pad["home"], team_b["id"]);
    assert_eq!(pad["text"], "# Plan\nship");

    for id in moved["todos"].as_array().unwrap() {
        call(
            &a,
            "todo.delete",
            json!({"operation":format!("moved-todo-{}", id["from"]),"ids":[id["from"]]}),
        )
        .await;
    }
    for pad in moved["pads"].as_array().unwrap() {
        call(
            &a,
            "pad.delete",
            json!({"name":pad["from"],"operation":format!("moved-pad-{}", pad["from"])}),
        )
        .await;
    }
    assert_eq!(call(&a, "todo.list", json!({})).await, json!([]));
    assert_eq!(call(&a, "pad.list", json!({})).await, json!([]));
}

#[tokio::test]
async fn rm9814d_a_shared_todo_stays_and_the_move_names_it() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    let other = named(&tree(&a).await, "child").unwrap().clone();
    let key = call(&a, "daemon.ping", Value::Null).await["projectKey"]
        .as_str()
        .unwrap()
        .to_string();
    let shared = call(
        &a,
        "todo.create",
        json!({"title":"shared","owner":{"kind":"agent","id":other["id"],"parent":null}}),
    )
    .await;
    call(
        &a,
        "todo.move",
        json!({"id":shared["id"],"home":door["id"]}),
    )
    .await;
    call(&a, "pad.create", json!({"name":"kept","text":"x"})).await;
    call(&a, "pad.move", json!({"name":"kept","home":door["id"]})).await;
    let stayer = call(&a, "todo.create", json!({"title":"stayer"})).await;
    call(
        &a,
        "todo.addRef",
        json!({"id":stayer["id"],"url":format!("roundup://pad/kept?project={key}")}),
    )
    .await;

    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();

    let stays = moved["stays"].as_array().unwrap();
    assert_eq!(stays.len(), 2, "{stays:#?}");
    assert_eq!(stays[0]["title"], "shared");
    assert_eq!(stays[1]["title"], "kept");
    assert!(
        stays
            .iter()
            .all(|stay| stay["reason"].as_str().unwrap().ends_with('.'))
    );
    assert_eq!(call(&b, "todo.list", json!({})).await, json!([]));
    assert_eq!(call(&b, "pad.list", json!({})).await, json!([]));
}

#[tokio::test]
async fn rm9814d_reissued_ids_keep_every_reference() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    let sown = seed(&a, &door).await;
    call(&b, "todo.create", json!({"title":"already here"})).await;
    call(&b, "todo.create", json!({"title":"and here"})).await;
    call(&b, "pad.create", json!({"name":"plan","text":"b's own"})).await;
    let key = call(&a, "daemon.ping", Value::Null).await["projectKey"]
        .as_str()
        .unwrap()
        .to_string();

    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();

    let todos = call(&b, "todo.list", json!({})).await;
    let homed = titled(&todos, "homed");
    let owned = titled(&todos, "owned");
    assert_ne!(homed["id"], sown["homed"]["id"]);
    assert_eq!(homed["blockers"], json!([owned["id"]]));
    assert_eq!(
        call(&b, "pad.read", json!({"name":"plan"})).await["text"],
        "b's own"
    );
    let pads = moved["pads"].as_array().unwrap();
    assert_eq!(pads[0]["from"], "plan");
    assert_ne!(pads[0]["to"], "plan");
    let url = homed["refs"][0].as_str().unwrap();
    assert!(url.contains(pads[0]["to"].as_str().unwrap()), "{url} {key}");
    assert!(!url.contains(&key), "{url}");
}

#[tokio::test]
async fn rm9814e_a_todo_or_pad_that_cannot_be_written_leaves_both_projects_as_they_were() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    seed(&a, &door).await;
    call(&b, "todo.create", json!({"title":"already here"})).await;
    let target = steady(tree(&b).await);
    let todos = call(&b, "todo.list", json!({})).await;
    let pads = call(&b, "pad.list", json!({})).await;
    let source = steady(tree(&a).await);
    let bundle = a
        .user
        .request("rail.moveToProject", json!({"id": door["id"]}))
        .await
        .unwrap();

    let mut broken_todo = bundle.clone();
    broken_todo["todos"][1]["todo"]["refs"] = json!(["https://example.com"]);
    let mut broken_pad = bundle.clone();
    broken_pad["pads"][0]["name"] = json!("../escape");
    for broken in [broken_todo, broken_pad] {
        assert!(
            b.user
                .request("rail.moveFromProject", broken)
                .await
                .is_err()
        );
        assert_eq!(steady(tree(&b).await), target);
        assert_eq!(call(&b, "todo.list", json!({})).await, todos);
        assert_eq!(call(&b, "pad.list", json!({})).await, pads);
        assert_eq!(steady(tree(&a).await), source);
    }
}

#[tokio::test]
async fn rm9814f_a_moved_agent_keeps_role_spawner_pin_and_spawn_prompt() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    let first = named(&tree(&a).await, "first").unwrap().clone();
    let prompt = a
        .user
        .request("agent.spawnPrompt", json!({"id": first["id"]}))
        .await
        .unwrap();
    let kept = |bundle: &Value| {
        let node = bundle["nodes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|moved| moved["node"]["name"] == "first")
            .unwrap()
            .clone();
        (
            node["role"].clone(),
            node["spawner"].is_null(),
            node["spawn_prompt"].clone(),
            node["pin"].clone(),
        )
    };
    let bundle_a = a
        .user
        .request("rail.moveToProject", json!({"id": door["id"]}))
        .await
        .unwrap();
    assert_eq!(kept(&bundle_a).0, json!("job"));
    assert!(!kept(&bundle_a).1);

    move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    let in_b = tree(&b).await;
    let team_b = named(&in_b, "team").unwrap();
    let bundle_b = b
        .user
        .request("rail.moveToProject", json!({"id": team_b["id"]}))
        .await
        .unwrap();
    assert_eq!(kept(&bundle_b), kept(&bundle_a));
    let moved_first = named(&in_b, "first").unwrap();
    let in_b_prompt = b
        .user
        .request("agent.spawnPrompt", json!({"id": moved_first["id"]}))
        .await
        .unwrap();
    assert_eq!(in_b_prompt, prompt);
    let spawner = bundle_b["nodes"]
        .as_array()
        .unwrap()
        .iter()
        .find(|moved| moved["node"]["name"] == "first")
        .unwrap()["spawner"]
        .clone();
    assert_eq!(spawner, team_b["id"]);
}

#[tokio::test]
async fn rm9814f_a_moved_door_keeps_its_status() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    let status_a = named(&tree(&a).await, "team").unwrap()["status"].clone();
    assert!(!status_a.is_null());

    move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    assert_eq!(named(&tree(&b).await, "team").unwrap()["status"], status_a);
}

fn saved_for(config: &Path, cwd: &Path) -> std::path::PathBuf {
    let folder: String = std::fs::canonicalize(cwd)
        .unwrap()
        .to_string_lossy()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
        .collect();
    config
        .join("projects")
        .join(folder)
        .join(format!("{SESSION}.jsonl"))
}

async fn sharing_one_config() -> (Run, Run, Value, std::path::PathBuf) {
    let a = Run::start_with(repository).await;
    let config = a.dir.path().join("config");
    std::fs::create_dir_all(&config).unwrap();
    let shared = config.clone();
    let b = Run::start_with(move |dir| {
        repository(dir);
        std::os::unix::fs::symlink(&shared, dir.join("config")).unwrap();
    })
    .await;
    let door = team(&a, false).await;
    let source = saved_for(&config, a.dir.path());
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::rename(
        config.join(format!("projects/-fixture/{SESSION}.jsonl")),
        &source,
    )
    .unwrap();
    (a, b, door, source)
}

#[tokio::test]
async fn rm9814i_a_conversation_moves_between_projects_sharing_one_config_folder() {
    let (a, b, door, source) = sharing_one_config().await;
    let config = a.dir.path().join("config");

    let old_first = named(&tree(&a).await, "first").unwrap()["id"].clone();
    let moved = move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();
    let target = saved_for(&config, b.dir.path());
    assert!(target.is_file(), "B holds the conversation");
    assert!(source.is_file(), "A keeps its copy until the move commits");
    for name in ["first", "second"] {
        let id = named(&tree(&a).await, name).unwrap()["id"].clone();
        a.user
            .request("agent.stop", json!({"id": id}))
            .await
            .unwrap();
    }

    a.user
        .request(
            "rail.remove",
            json!({"id": door["id"], "operation": "moved"}),
        )
        .await
        .unwrap();
    assert!(!source.exists(), "A gave its copy up");
    assert!(target.is_file(), "B's copy stays");
    let first = moved["ids"]
        .as_array()
        .unwrap()
        .iter()
        .find(|id| id["from"] == old_first)
        .unwrap()["to"]
        .clone();
    let resumed = b
        .user
        .request("agent.resume", json!({"id": first}))
        .await
        .unwrap();
    assert!(resumed["terminal_id"].is_string(), "{resumed}");
}

#[tokio::test]
async fn rm9814i_a_rolled_back_move_leaves_the_source_conversation_as_it_was() {
    let (a, b, door, source) = sharing_one_config().await;
    let before = std::fs::read(&source).unwrap();
    let mut bundle = a
        .user
        .request("rail.moveToProject", json!({"id": door["id"]}))
        .await
        .unwrap();
    bundle["nodes"][2]["conversation"] =
        json!({"session":"not-a-session","records":"{}\n","source":""});

    let failed = b.user.request("rail.moveFromProject", bundle).await;

    assert!(failed.is_err());
    assert_eq!(std::fs::read(&source).unwrap(), before);
    let config = a.dir.path().join("config");
    assert!(!saved_for(&config, b.dir.path()).exists(), "B kept a copy");
}

#[tokio::test]
async fn rm9814k_a_moved_running_agent_leaves_the_source_rail() {
    let a = Run::start_with(repository).await;
    let b = Run::start_with(repository).await;
    let door = team(&a, false).await;
    move_across(&a, &b, door["id"].as_str().unwrap())
        .await
        .unwrap();

    let removal = a
        .user
        .request(
            "rail.remove",
            json!({"id": door["id"], "operation": "moved"}),
        )
        .await
        .unwrap();

    assert_eq!(removal["kept"], json!([]), "{removal:#?}");
    let left = tree(&a).await;
    for name in ["team", "first", "second"] {
        assert!(
            named(&left, name).is_none(),
            "{name} stayed in A: {left:#?}"
        );
    }
    let in_b = tree(&b).await;
    for name in ["team", "first", "second"] {
        assert!(named(&in_b, name).is_some(), "{name} missing in B");
    }
}
