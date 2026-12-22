#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const BOUND: Duration = Duration::from_secs(5);

struct Run {
    client: Client,
    door: String,
    dir: tempfile::TempDir,
}

impl Run {
    async fn call(&self, method: &str, params: Value) -> Value {
        self.client.request(method, params).await.unwrap()
    }

    async fn node(&self, id: &str) -> Value {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .unwrap()
            .clone()
    }

    async fn signal(&self, id: &str, event: &str) {
        let attempt = self.node(id).await["attempt"].clone();
        self.call(
            "agent.signal",
            json!({"id":id,"attempt":attempt,"payload":{"hook_event_name":event}}),
        )
        .await;
    }

    async fn spawn(&self, name: &str, branch: &str) -> Value {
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

async fn started() -> (
    Run,
    tokio::task::JoinHandle<std::io::Result<()>>,
    Arc<rupd::Daemon>,
) {
    let dir = tempfile::tempdir().unwrap();
    let project = dir.path();
    git(project, &["init", "-q", "-b", "main"]);
    git(project, &["commit", "-q", "--allow-empty", "-m", "base"]);
    let fake = project.join("fake-claude");
    std::fs::write(&fake, "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nwhile read line; do :; done\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = project.join("rup");
    std::fs::write(&rup, "").unwrap();
    let launcher = agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        project.join("claude.json"),
        rup,
        None,
    );
    let (daemon, watchers) =
        rupd::test_support::daemon_with_clock(project, &project.join("data"), launcher, || 1);
    let daemon = Arc::new(daemon);
    let socket = project.join("rupd.sock");
    let server = tokio::spawn(rupd::serve(
        UnixListener::bind(&socket).unwrap(),
        Arc::clone(&daemon),
        watchers,
    ));
    let client = Client::connect(&socket).await.unwrap();
    let mut run = Run {
        client,
        door: String::new(),
        dir,
    };
    run.door = run
        .call("rail.createWorkstream", json!({"name":"Ship"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.call("rail.startDoor", json!({"id":run.door})).await;
    run.signal(&run.door.clone(), "UserPromptSubmit").await;
    (run, server, daemon)
}

#[tokio::test]
async fn je10771a_ended_note_names_unpushed_commits() {
    let (run, server, daemon) = started().await;
    let remote = tempfile::tempdir().unwrap();
    git(remote.path(), &["init", "-q", "--bare"]);
    git(
        run.dir.path(),
        &["remote", "add", "origin", &remote.path().to_string_lossy()],
    );
    let sub = run.spawn("sub", "job").await;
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
    server.abort();
    daemon.stop_terminals().await.unwrap();
}

#[tokio::test]
async fn je10771a_job_with_no_unpushed_commit_gets_the_unchanged_note() {
    let (run, server, daemon) = started().await;
    let sub = run.spawn("sub", "job").await;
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
        "[ended] sub ended with 1 open Todos it owns and no report. Their owner is unchanged until you assign them; 0 open Todos of this Workstream are unassigned. Reconcile them. It is resumable: `agent_resume` continues its conversation."
    );
    server.abort();
    daemon.stop_terminals().await.unwrap();
}
