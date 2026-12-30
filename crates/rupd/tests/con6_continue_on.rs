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
    for args in [
        &["init", "-q", "-b", "main"][..],
        &[
            "-c",
            "user.name=t",
            "-c",
            "user.email=t@t",
            "commit",
            "-q",
            "--allow-empty",
            "-m",
            "x",
        ],
    ] {
        let mut git = std::process::Command::new("git");
        assert!(
            git.arg("-C")
                .arg(dir)
                .args(args)
                .status()
                .unwrap()
                .success()
        );
    }
}

async fn row(run: &Run, id: &Value) -> Value {
    let tree = run.user.request("rail.tree", ()).await.unwrap();
    let found = tree.as_array().unwrap().iter().find(|n| n["id"] == *id);
    found.cloned().unwrap_or(Value::Null)
}

async fn until(run: &Run, id: &Value, what: &str, ready: impl Fn(&Value) -> bool) {
    let seen = async {
        while !ready(&row(run, id).await) {
            tokio::task::yield_now().await;
        }
    };
    tokio::time::timeout(BOUND, seen)
        .await
        .unwrap_or_else(|_| panic!("{what}"));
}

async fn start(run: &Run, kind: &str, tag: &str) -> Value {
    let (method, params) = match kind {
        "agent" => (
            "agent.spawn",
            json!({"name": tag, "cwd": run.dir.path(), "engine": "claude-code", "model": "opus",
                "worktree": {"branch": tag},
                "order": {"kind": "work", "title": "Migrate", "ask": "migrate", "done": "migrated", "limits": ["none"]}}),
        ),
        "door" => ("rail.createWorkstream", json!({"name": tag})),
        _ => ("agent.createMode", json!({"name": tag, "prompt": "review"})),
    };
    let id = run.user.request(method, params).await.unwrap()["id"].clone();
    let begin = json!({"id": id, "engine": "claude-code", "model": "opus"});
    match kind {
        "door" => {
            let mut begin = begin;
            begin["prompt"] = json!("wait");
            run.user.request("rail.startDoor", begin).await.unwrap();
        }
        "mode" => {
            let mut begin = begin;
            begin["request"] = json!(format!("{tag}-start"));
            run.user.request("agent.restartMode", begin).await.unwrap();
        }
        _ => {}
    }
    until(run, &id, "a conversation", |n| {
        n["has_conversation"] == true && n["status"]["kind"] == "idle"
    })
    .await;
    id
}

async fn continue_on(
    run: &Run,
    kind: &str,
    id: &Value,
    engine: &str,
) -> Result<Value, rpc::RpcError> {
    let (method, params) = match kind {
        "door" => ("rail.startDoor", json!({"id": id, "engine": engine})),
        "agent" => (
            "agent.pickUp",
            json!({"id": id, "scope": null, "engine": engine}),
        ),
        _ => (
            "agent.restartMode",
            json!({"id": id, "engine": engine, "request": format!("{id}-{engine}")}),
        ),
    };
    run.user.request(method, params).await
}

async fn moved(run: &Run, kind: &str, live: bool) -> Option<String> {
    let id = start(run, kind, &format!("{kind}-{live}")).await;
    if !live {
        run.user
            .request("agent.stop", json!({"id": id}))
            .await
            .unwrap();
        until(run, &id, "a stop", |n| n["status"]["kind"] == "done").await;
    }
    let old = row(run, &id).await;
    let what = format!("{kind} live={live}");
    match continue_on(run, kind, &id, "agy").await {
        Err(err) => Some(format!("{what}: {}", err.message)),
        Ok(new) => {
            let new = row(run, &new["id"]).await;
            let got = (&new["engine"], &new["model"], &new["worktree"]);
            (got != (&json!("agy"), &Value::Null, &old["worktree"]))
                .then(|| format!("{what}: {got:?}"))
        }
    }
}

async fn case(kind: &str, live: bool) {
    let run = Run::start_with(prepare).await;
    let wrong = moved(&run, kind, live).await;
    assert!(wrong.is_none(), "{wrong:?}");
}

macro_rules! each {
    ($($name:ident: $kind:literal, $live:literal;)*) => {$(
        #[tokio::test(flavor = "multi_thread")]
        async fn $name() {
            case($kind, $live).await;
        }
    )*};
}

each! {
    con6_continue_on_moves_a_live_or_stopped_row_of_every_kind_with_its_worktree_door_live: "door", true;
    con6_continue_on_moves_a_live_or_stopped_row_of_every_kind_with_its_worktree_door_stopped: "door", false;
    con6_continue_on_moves_a_live_or_stopped_row_of_every_kind_with_its_worktree_agent_live: "agent", true;
    con6_continue_on_moves_a_live_or_stopped_row_of_every_kind_with_its_worktree_agent_stopped: "agent", false;
    con6_continue_on_moves_a_live_or_stopped_row_of_every_kind_with_its_worktree_mode_live: "mode", true;
    con6_continue_on_moves_a_live_or_stopped_row_of_every_kind_with_its_worktree_mode_stopped: "mode", false;
}

#[tokio::test(flavor = "multi_thread")]
async fn con6_an_engine_that_cannot_start_leaves_a_live_row_running() {
    let run = Run::start_with(prepare).await;
    let mut wrong = Vec::new();
    for kind in ["door", "agent", "mode"] {
        let id = start(&run, kind, kind).await;
        let refused = continue_on(&run, kind, &id, "nope").await.err();
        let now = row(&run, &id).await["status"]["kind"].clone();
        let named = refused
            .as_ref()
            .is_some_and(|err| err.message.contains("nope"));
        if !named || now != "idle" {
            wrong.push(format!(
                "{kind}: {:?}, row {now}",
                refused.map(|err| err.message)
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}

#[tokio::test(flavor = "multi_thread")]
async fn con7_an_engine_that_is_not_installed_leaves_a_live_row_running() {
    let run = Run::start_with(prepare).await;
    let mut wrong = Vec::new();
    for kind in ["door", "agent", "mode"] {
        let id = start(&run, kind, kind).await;
        let before = row(&run, &id).await;
        let refused = continue_on(&run, kind, &id, "codex").await.err();
        let after = row(&run, &id).await;
        let named = refused.as_ref().is_some_and(|err| {
            err.message.contains("Codex") && err.message.contains("not installed")
        });
        if !named || after["status"]["kind"] != "idle" || after["worktree"] != before["worktree"] {
            wrong.push(format!(
                "{kind}: {:?}, row {}",
                refused.map(|err| err.message),
                after["status"]["kind"]
            ));
        }
    }
    assert!(wrong.is_empty(), "{}", wrong.join("\n"));
}
