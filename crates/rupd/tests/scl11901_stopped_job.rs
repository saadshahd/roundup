#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::sync::Arc;

use rpc::Client;
use serde_json::{Value, json};
use tokio::net::UnixListener;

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

    async fn clear(&self, agents: &[&str]) -> Value {
        self.door_client
            .request(
                "workstream.clear_finished",
                json!({"id": self.door, "agents": agents, "todos": []}),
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

async fn stopped_job(run: &Run, name: &str) -> (String, String) {
    let order = json!({"kind": "work", "ask": "Do it", "done": "Done", "limits": []});
    let node = run
        .door_client
        .request(
            "agent.spawn",
            json!({"name": name, "parent": run.door, "cwd": run.dir.path(),
                   "role": "job", "order": order, "engine": "claude-code"}),
        )
        .await
        .unwrap();
    let id = node["id"].as_str().unwrap().to_owned();
    let path = run.node(&id).await["worktree"]["path"]
        .as_str()
        .expect("a Worktree")
        .to_owned();
    run.signal(
        &id,
        json!({"hook_event_name": "SessionStart", "session_id": "00000000-0000-4000-8000-000000011901", "source": "startup"}),
    )
    .await;
    run.turn(&id).await;
    run.door_client
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    (id, path)
}

async fn job_reports(run: &Run, id: &str) {
    let attempt = run.node(id).await["attempt"].as_str().unwrap().to_owned();
    rupd::test_support::record_report(&run.daemon, id, &attempt);
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11901a_a_stopped_job_with_no_report_is_refused_as_unreported() {
    let run = Run::start().await;
    let (clean, _) = stopped_job(&run, "clean").await;
    let (ahead, path) = stopped_job(&run, "ahead").await;
    std::fs::write(Path::new(&path).join("work.txt"), "done").unwrap();
    git(Path::new(&path), &["add", "-A"]);
    git(Path::new(&path), &["commit", "-q", "-m", "work"]);
    let (dirty, path) = stopped_job(&run, "dirty").await;
    std::fs::write(Path::new(&path).join("work.txt"), "unsaved").unwrap();
    let result = run.clear(&[&clean, &ahead, &dirty]).await;
    assert_eq!(
        reasons(&result),
        ["clean", "ahead", "dirty"].map(|n| (n.to_owned(), "unreported".to_owned()))
    );
    let rail = run.rail_ids().await;
    assert!([&clean, &ahead, &dirty].iter().all(|id| rail.contains(id)));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11901b_a_stopped_job_that_reported_is_cleared_as_scl10306_says() {
    let run = Run::start().await;
    let (clean, _) = stopped_job(&run, "clean").await;
    let (dirty, path) = stopped_job(&run, "dirty").await;
    job_reports(&run, &clean).await;
    job_reports(&run, &dirty).await;
    std::fs::write(Path::new(&path).join("work.txt"), "unsaved").unwrap();
    let result = run.clear(&[&clean, &dirty]).await;
    assert_eq!(
        reasons(&result),
        [("dirty".to_owned(), "dirty_worktree".to_owned())]
    );
    assert!(!run.rail_ids().await.contains(&clean));
    run.finish().await;
}

#[tokio::test(flavor = "multi_thread")]
async fn scl11901c_a_resumed_job_with_no_report_is_refused_as_unreported() {
    let run = Run::start().await;
    let (id, _) = stopped_job(&run, "again").await;
    job_reports(&run, &id).await;
    run.door_client
        .request("agent.resume", json!({"id": id}))
        .await
        .unwrap();
    run.turn(&id).await;
    run.door_client
        .request("agent.stop", json!({"id": id}))
        .await
        .unwrap();
    let result = run.clear(&[&id]).await;
    assert_eq!(result["refused"][0]["id"], json!(id), "{result}");
    assert_eq!(result["refused"][0]["reason"], "unreported", "{result}");
    assert!(run.rail_ids().await.contains(&id));
    run.finish().await;
}
