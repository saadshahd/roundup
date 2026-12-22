#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

const BOUND: Duration = Duration::from_secs(10);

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

struct Run {
    user: Client,
    door_client: Client,
    door: String,
    dir: tempfile::TempDir,
    server: tokio::task::JoinHandle<std::io::Result<()>>,
    daemon: Arc<rupd::Daemon>,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        std::fs::write(project.join("seed"), "seed").unwrap();
        git(project, &["init", "-q", "-b", "main"]);
        git(project, &["add", "-A"]);
        git(project, &["commit", "-q", "-m", "seed"]);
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
        let data = project.join("data");
        let (daemon, watchers) =
            rupd::test_support::daemon_with_clock(project, &data, launcher, || 1);
        let daemon = Arc::new(daemon);
        let socket = project.join("rupd.sock");
        let server = tokio::spawn(rupd::serve(
            UnixListener::bind(&socket).unwrap(),
            Arc::clone(&daemon),
            watchers,
        ));
        let user = Client::connect(&socket).await.unwrap();
        user.request("project.setWorktrees", json!({"on": true, "check": null}))
            .await
            .unwrap();
        let door = user
            .request("rail.createWorkstream", json!({"name": "Ship"}))
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        user.request("rail.startDoor", json!({"id": door}))
            .await
            .unwrap();
        let door_client = Client::connect(&socket).await.unwrap();
        door_client
            .request(
                "daemon.identify",
                json!({"actor": {"kind": "agent", "id": door, "parent": null}}),
            )
            .await
            .unwrap();
        let run = Self {
            user,
            door_client,
            door: door.clone(),
            dir,
            server,
            daemon,
        };
        run.turn(&door).await;
        run
    }

    async fn call(&self, method: &str, params: Value) -> Value {
        self.user
            .request(method, params)
            .await
            .unwrap_or_else(|err| panic!("{method}: {err}"))
    }

    async fn node(&self, id: &str) -> Value {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }

    async fn signal(&self, id: &str, payload: Value) {
        let attempt = self.node(id).await["attempt"].clone();
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await;
    }

    async fn turn(&self, id: &str) {
        for event in ["UserPromptSubmit", "Stop"] {
            self.signal(id, json!({"hook_event_name": event, "prompt": "go"}))
                .await;
        }
    }

    async fn agent(&self, name: &str) -> String {
        let node = self
            .call(
                "agent.spawn",
                json!({"name": name, "parent": self.door, "cwd": self.dir.path()}),
            )
            .await;
        let id = node["id"].as_str().unwrap().to_owned();
        self.turn(&id).await;
        id
    }

    async fn notes(&self, tag: &str) -> usize {
        self.call("message.list", json!({"to": self.door}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap().starts_with(tag))
            .count()
    }

    async fn settle(&self) {
        self.call("todo.create", json!({"title": "pass"})).await;
        tokio::time::timeout(BOUND, async {
            while self.notes("[settled]").await == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("no [settled] note");
    }

    async fn clear(&self, agents: &[&str], todos: &[u32]) -> Value {
        self.door_client
            .request(
                "workstream.clear_finished",
                json!({"id": self.door, "agents": agents, "todos": todos}),
            )
            .await
            .unwrap()
    }

    async fn rail_ids(&self) -> Vec<String> {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn finish(self) {
        self.server.abort();
        self.daemon.stop_terminals().await.unwrap();
    }
}
fn reasons(result: &Value) -> Vec<(String, String)> {
    result["refused"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| {
            (
                i["name"].as_str().unwrap().to_owned(),
                i["reason"].as_str().unwrap().to_owned(),
            )
        })
        .collect()
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11916a_a_comma_joined_entry_clears_each_finished_child() {
    let run = Run::start().await;
    let first = run.agent("First").await;
    let second = run.agent("Second").await;
    let other = run
        .call("rail.createWorkstream", json!({"name": "Other"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    let stranger = run
        .call(
            "agent.spawn",
            json!({"name": "Stranger", "parent": other, "cwd": run.dir.path()}),
        )
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.settle().await;

    let entry = format!("{first}, {second},{stranger},{first}");
    let result = run.clear(&[&entry, &first], &[]).await;
    let cleared: Vec<_> = result["cleared"]
        .as_array()
        .unwrap()
        .iter()
        .map(|i| i["id"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(cleared, [first.clone(), second.clone()]);
    assert_eq!(
        reasons(&result),
        [("Stranger".to_owned(), "not_in_workstream".to_owned())]
    );
    let rail = run.rail_ids().await;
    assert!(!rail.contains(&first) && !rail.contains(&second));
    assert!(rail.contains(&stranger));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11916b_an_unmatched_part_is_refused_alone() {
    let run = Run::start().await;
    let finished = run.agent("Finish PR").await;
    run.settle().await;

    let entry = format!("Nobody Here,{finished}");
    let result = run.clear(&[&entry], &[]).await;
    assert_eq!(
        reasons(&result),
        [("Nobody Here".to_owned(), "not_in_workstream".to_owned())]
    );
    assert_eq!(result["cleared"].as_array().unwrap().len(), 1);
    assert!(!run.rail_ids().await.contains(&finished));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11916c_a_name_with_a_comma_is_never_split() {
    let run = Run::start().await;
    let whole = run.agent("Fix a,b").await;
    let part = run.agent("a").await;
    run.settle().await;

    let result = run.clear(&["Fix a,b"], &[]).await;
    let cleared = result["cleared"].as_array().unwrap();
    assert_eq!(cleared.len(), 1);
    assert_eq!(cleared[0]["id"], whole);
    assert!(run.rail_ids().await.contains(&part));

    run.agent("twin").await;
    let other = run
        .call("rail.createWorkstream", json!({"name": "Other"}))
        .await["id"]
        .as_str()
        .unwrap()
        .to_owned();
    run.call(
        "agent.spawn",
        json!({"name": "twin", "parent": other, "cwd": run.dir.path()}),
    )
    .await;
    let error = run
        .door_client
        .request(
            "workstream.clear_finished",
            json!({"id": run.door, "agents": ["x,twin"], "todos": []}),
        )
        .await
        .unwrap_err();
    assert!(error.message.contains("ambiguous Agent"), "{error:?}");
    run.finish().await;
}
