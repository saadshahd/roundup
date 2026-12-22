#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::{HOLDS_ITS_TERMINAL, Served};
use std::process::Command;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use std::time::Duration;

use serde_json::{Value, json};

const STALL_MS: i64 = 10 * 60 * 1000;
const BOUND: Duration = Duration::from_secs(5);

struct Run {
    served: Served,
    door: String,
    dir: tempfile::TempDir,
}

impl Run {
    async fn start(
        dir: tempfile::TempDir,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> Self {
        let served = Served::start(dir.path(), HOLDS_ITS_TERMINAL, clock).await;
        let door = served.workstream("Ship").await;
        served.call("rail.startDoor", json!({"id":door})).await;
        let run = Self { served, door, dir };
        run.prompted(&run.door).await;
        run
    }

    async fn call(&self, method: &str, params: Value) -> Value {
        self.served.call(method, params).await
    }

    async fn prompted(&self, id: &str) {
        self.served
            .signal(id, json!({"hook_event_name":"UserPromptSubmit"}))
            .await;
    }

    async fn spawn(&self, name: &str) -> String {
        let node = self
            .call(
                "agent.spawn",
                json!({"name":name,"parent":self.door,"cwd":self.dir.path()}),
            )
            .await;
        node["id"].as_str().unwrap().to_owned()
    }

    async fn spawn_in_worktree(&self, name: &str, branch: &str) -> Value {
        self.call(
            "agent.spawn",
            json!({"name":name,"parent":self.door,"cwd":self.dir.path(),"worktree":{"branch":branch}}),
        )
        .await
    }

    async fn pass(&self) {
        self.call("todo.create", json!({"title":"pass"})).await;
    }

    async fn notes(&self, tag: &str) -> Vec<String> {
        self.call("message.list", json!({}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| {
                m["to"] == self.door.as_str() && m["from"] == json!(contracts::Actor::daemon())
            })
            .filter_map(|m| m["body"].as_str())
            .filter(|b| b.starts_with(tag))
            .map(str::to_owned)
            .collect()
    }

    async fn note_naming(&self, tag: &str, name: &str) -> String {
        tokio::time::timeout(BOUND, async {
            loop {
                if let Some(note) = self.notes(tag).await.into_iter().find(|b| b.contains(name)) {
                    return note;
                }
                tokio::task::yield_now().await;
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no {tag} note naming {name}"))
    }
}

#[tokio::test]
async fn dcl5_end_and_stall_facts_reach_the_door_through_the_daemon() {
    let dir = tempfile::tempdir().unwrap();
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let run = Run::start(dir, move || clock.load(Ordering::SeqCst)).await;

    let sub = run.spawn("sub").await;
    let owner = json!({"kind":"agent","id":sub,"parent":run.door});
    for i in 0..7 {
        let todo = run
            .call(
                "todo.create",
                json!({"title":format!("owned {i}"),"owner":owner}),
            )
            .await;
        run.call("todo.move", json!({"id":todo["id"],"home":run.door}))
            .await;
    }
    run.call("agent.stop", json!({"id":sub})).await;
    run.pass().await;
    let ended = run.note_naming("[ended]", "sub").await;
    assert!(ended.contains("7 open Todos"), "{ended}");
    let todos = run.call("todo.list", Value::Null).await;
    let owned = todos
        .as_array()
        .unwrap()
        .iter()
        .filter(|t| t["owner"]["id"] == sub.as_str())
        .count();
    assert_eq!(owned, 7, "owners are unchanged");

    let first = run.spawn("idle-one").await;
    run.prompted(&first).await;
    now.store(STALL_MS + 1, Ordering::SeqCst);
    run.pass().await;
    run.note_naming("[stalled]", "idle-one").await;
    assert_eq!(
        run.served.node(&run.door).await.unwrap()["status"]["label"],
        "stalled"
    );
    let second = run.spawn("idle-two").await;
    run.prompted(&second).await;
    now.store(2 * STALL_MS + 2, Ordering::SeqCst);
    run.pass().await;
    run.note_naming("[stalled]", "idle-two").await;
    assert_eq!(run.notes("[ended]").await.len(), 1);
    let stalled = run.notes("[stalled]").await;
    assert_eq!(
        stalled.iter().filter(|b| b.contains("idle-one")).count(),
        1,
        "{stalled:?}"
    );
    assert!(
        stalled.iter().all(|b| !b.contains("Ship")),
        "the Door's stall is a row label, not a note: {stalled:?}"
    );
    run.served.stop().await;
}

fn git(dir: &std::path::Path, args: &[&str]) -> String {
    let out = Command::new("git")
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
    String::from_utf8(out.stdout).unwrap()
}

async fn started_in_a_repository() -> Run {
    let dir = tempfile::tempdir().unwrap();
    git(dir.path(), &["init", "-q", "-b", "main"]);
    git(dir.path(), &["commit", "-q", "--allow-empty", "-m", "base"]);
    Run::start(dir, || 1).await
}

#[tokio::test]
async fn je10771a_ended_note_names_unpushed_commits() {
    let run = started_in_a_repository().await;
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    git(
        run.dir.path(),
        &["remote", "add", "origin", &remote.path().to_string_lossy()],
    );
    let sub = run.spawn_in_worktree("sub", "job").await;
    let tree = sub["worktree"]["path"].as_str().unwrap().to_owned();
    let tree = std::path::Path::new(&tree);
    git(tree, &["commit", "-q", "--allow-empty", "-m", "pushed"]);
    git(tree, &["push", "-q", "origin", "job"]);
    for n in 1..=7 {
        git(
            tree,
            &["commit", "-q", "--allow-empty", "-m", &format!("step {n}")],
        );
    }

    run.call("agent.stop", json!({"id":sub["id"]})).await;
    run.pass().await;

    let note = run.note_naming("[ended]", "sub").await;
    assert!(note.contains("job"), "{note}");
    for n in 3..=7 {
        assert!(note.contains(&format!("step {n}")), "{note}");
    }
    assert!(
        !note.contains("step 2") && !note.contains(" pushed"),
        "{note}"
    );
    assert!(note.contains("2 more"), "{note}");
    run.served.stop().await;
}

#[tokio::test]
async fn je10771a_job_with_no_unpushed_commit_gets_the_unchanged_note() {
    let run = started_in_a_repository().await;
    let sub = run.spawn_in_worktree("sub", "job").await;
    let owner = json!({"kind":"agent","id":sub["id"],"parent":run.door});
    let todo = run
        .call("todo.create", json!({"title":"owned","owner":owner}))
        .await;
    run.call("todo.move", json!({"id":todo["id"],"home":run.door}))
        .await;

    run.call("agent.stop", json!({"id":sub["id"]})).await;
    run.pass().await;

    let note = run.note_naming("[ended]", "sub").await;
    assert_eq!(
        note,
        "[ended] sub ended with 1 open Todos it owns and no report. Their owner is unchanged until you assign them; 0 open Todos of this Workstream are unassigned. Reconcile them."
    );
    run.served.stop().await;
}
