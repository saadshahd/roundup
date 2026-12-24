#![allow(
    dead_code,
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

pub const BOUND: Duration = Duration::from_secs(10);

pub fn git(dir: &Path, args: &[&str]) {
    let ok = std::process::Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .status()
        .unwrap()
        .success();
    assert!(ok, "git {args:?}");
}

pub struct Run {
    pub user: Client,
    pub door_client: Client,
    pub door: String,
    pub key: String,
    pub dir: tempfile::TempDir,
    pub server: tokio::task::JoinHandle<std::io::Result<()>>,
    pub daemon: Arc<rupd::Daemon>,
}

impl Run {
    pub async fn start() -> Self {
        Self::start_with(None).await
    }

    pub async fn start_with(fault: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path();
        std::fs::write(project.join("seed"), "seed").unwrap();
        git(project, &["init", "-q", "-b", "main"]);
        git(project, &["add", "-A"]);
        git(project, &["commit", "-q", "-m", "seed"]);
        let fake = project.join("fake-claude");
        std::fs::write(&fake, "#!/bin/sh\nif [ \"$1\" = plugin ] && [ \"$2\" = test ]; then echo 'Q11 runtime hook closure: 1 pass'; exit 0; fi\nif [ -e \"$(dirname \"$0\")/bg-shell\" ]; then bash -c 'sleep 60; :' shell-snapshots/rwe.sh eval 'sleep 60' </dev/null >/dev/null 2>&1 & fi\nwhile read line; do :; done\n").unwrap();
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
        let (daemon, watchers) = match fault {
            Some(op) => {
                rupd::test_support::daemon_with_messages_fault(project, &data, launcher, || 1, op)
            }
            None => rupd::test_support::daemon_with_clock(project, &data, launcher, || 1),
        };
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
        let key = user.request("daemon.ping", Value::Null).await.unwrap()["projectKey"]
            .as_str()
            .unwrap()
            .to_owned();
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
            key,
            dir,
            server,
            daemon,
        };
        run.turn(&door).await;
        run
    }

    pub async fn call(&self, method: &str, params: Value) -> Value {
        self.user
            .request(method, params)
            .await
            .unwrap_or_else(|err| panic!("{method}: {err}"))
    }

    pub async fn node(&self, id: &str) -> Value {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .cloned()
            .unwrap_or(Value::Null)
    }

    pub async fn signal(&self, id: &str, payload: Value) {
        let attempt = self.node(id).await["attempt"].clone();
        self.call(
            "agent.signal",
            json!({"id": id, "attempt": attempt, "payload": payload}),
        )
        .await;
    }

    pub async fn turn(&self, id: &str) {
        for event in ["UserPromptSubmit", "Stop"] {
            self.signal(id, json!({"hook_event_name": event, "prompt": "go"}))
                .await;
        }
    }

    pub async fn agent(&self, name: &str) -> String {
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

    pub async fn asks(&self, id: &str) {
        self.signal(
            id,
            json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
                   "tool_input": {"command": "ls"}}),
        )
        .await;
    }

    pub async fn todo(&self, title: &str, done: bool) -> u32 {
        let todo = self.call("todo.create", json!({"title": title})).await;
        let id = todo["id"].as_u64().unwrap() as u32;
        self.call("todo.move", json!({"id": id, "home": self.door}))
            .await;
        if done {
            self.call("todo.complete", json!({"id": id})).await;
        }
        id
    }

    pub async fn pad(&self, name: &str) -> Value {
        self.call("pad.create", json!({"name": name, "text": "notes"}))
            .await;
        self.call("pad.move", json!({"name": name, "home": self.door}))
            .await;
        self.call("pad.read", json!({"name": name})).await
    }

    pub async fn notes(&self, tag: &str) -> usize {
        self.call("message.list", json!({"to": self.door}))
            .await
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap().starts_with(tag))
            .count()
    }

    pub async fn settle(&self) {
        self.call("todo.create", json!({"title": "pass"})).await;
        tokio::time::timeout(BOUND, async {
            while self.notes("[settled]").await == 0 {
                tokio::task::yield_now().await;
            }
        })
        .await
        .expect("no [settled] note");
    }

    pub async fn clear(&self, agents: &[&str], todos: &[u32]) -> Value {
        self.door_client
            .request(
                "workstream.clear_finished",
                json!({"id": self.door, "agents": agents, "todos": todos}),
            )
            .await
            .unwrap()
    }

    pub async fn rail_ids(&self) -> Vec<String> {
        let tree = self.call("rail.tree", Value::Null).await;
        tree.as_array()
            .unwrap()
            .iter()
            .map(|n| n["id"].as_str().unwrap().to_owned())
            .collect()
    }

    pub async fn todo_ids(&self) -> Vec<u32> {
        let todos = self.call("todo.list", Value::Null).await;
        todos
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_u64().unwrap() as u32)
            .collect()
    }

    pub async fn removal_project(&self) -> String {
        let shelf = self
            .call("rail.createWorkstream", json!({"name": "Probe"}))
            .await;
        let rail = self
            .call(
                "rail.remove",
                json!({"id": shelf["id"], "operation": "probe-rail"}),
            )
            .await;
        rail["deletion"]["project"].as_str().unwrap().to_owned()
    }

    pub async fn settled_notes(&self) -> usize {
        let mut seen = self.notes("[settled]").await;
        let mut quiet = 0;
        rupd::test_support::within("[settled] notes to stop arriving", BOUND, async {
            while quiet < 200 {
                tokio::task::yield_now().await;
                let now = self.notes("[settled]").await;
                quiet = if now == seen { quiet + 1 } else { 0 };
                seen = now;
            }
        })
        .await;
        seen
    }

    pub async fn finish(self) {
        self.server.abort();
        self.daemon.stop_terminals().await.unwrap();
    }
}

pub fn reasons(result: &Value) -> Vec<(String, String)> {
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

pub struct Scene {
    pub landed: Vec<String>,
    pub unlanded: String,
    pub asking: String,
    pub done: Vec<u32>,
    pub open: u32,
    pub result: Value,
    pub told: usize,
}

pub async fn scene(run: &Run) -> Scene {
    let landed = vec![
        run.agent("one").await,
        run.agent("two").await,
        run.agent("three").await,
    ];
    let unlanded = run.agent("unlanded").await;
    let tree = run.node(&unlanded).await;
    let path = tree["worktree"]["path"].as_str().expect("a Worktree");
    std::fs::write(Path::new(path).join("work.txt"), "not landed").unwrap();
    let asking = run.agent("asking").await;
    let mut done = Vec::new();
    for i in 0..4 {
        done.push(run.todo(&format!("done {i}"), true).await);
    }
    let open = run.todo("open", false).await;
    run.settle().await;
    run.asks(&asking).await;
    let told = run.settled_notes().await;
    let mut agents: Vec<&str> = landed.iter().map(String::as_str).collect();
    agents.extend([unlanded.as_str(), asking.as_str()]);
    let todos: Vec<u32> = done.iter().copied().chain([open]).collect();
    let result = run.clear(&agents, &todos).await;
    Scene {
        landed,
        unlanded,
        asking,
        done,
        open,
        told,
        result,
    }
}
