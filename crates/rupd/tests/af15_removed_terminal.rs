#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::{Path, PathBuf};

use rpc::Client;
use serde_json::{Value, json};

struct World {
    daemon: rupd_harness::Rupd,
    dir: tempfile::TempDir,
    _data: tempfile::TempDir,
    user: Client,
}

impl World {
    async fn start() -> Self {
        Self::start_in(tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap()).await
    }

    async fn restart(self) -> Self {
        let Self {
            daemon, dir, _data, ..
        } = self;
        drop(daemon);
        let _ = std::fs::remove_file(dir.path().join("rupd.sock"));
        Self::start_in(dir, _data).await
    }

    async fn start_in(dir: tempfile::TempDir, data: tempfile::TempDir) -> Self {
        let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let rup = rupd.with_file_name("rup");
        assert!(rup.is_file(), "cargo build -p rup first");
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
        let wrapper = dir.path().join("claude");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nprintf 'WORD%s ' \"$ROUNDUP_AGENT\"\nexec {} \"$@\"\n",
                fake.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            &wrapper,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let daemon = rupd_harness::start(&rupd, dir.path(), true, |command| {
            command
                .current_dir(dir.path())
                .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
                .env("ROUNDUP_RUP_BIN", &rup)
                .env("ROUNDUP_CLAUDE_BIN", &wrapper)
                .env("FAKE_CLAUDE_LAUNCH_LOG", dir.path().join("launch"))
                .env("FAKE_CLAUDE_INPUT_LOG", dir.path().join("input"))
                .env("ROUNDUP_DATA_DIR", data.path());
        });
        let user = Client::connect(&daemon.socket).await.unwrap();
        Self {
            daemon,
            dir,
            _data: data,
            user,
        }
    }

    async fn as_agent(&self, id: &str) -> Client {
        let client = Client::connect(&self.daemon.socket).await.unwrap();
        client
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":id,"parent":null}}),
            )
            .await
            .unwrap();
        client
    }

    async fn workstream(&self, name: &str) -> String {
        let node = self
            .user
            .request("rail.createWorkstream", json!({"name":name,"parent":null}))
            .await
            .unwrap();
        node["id"].as_str().unwrap().to_owned()
    }

    async fn spawn(&self, by: &Client, parent: &str) -> String {
        let mut params = json!({"cwd":self.dir.path(),"prompt":null,"parent":parent});
        if !std::ptr::eq(by, &self.user) {
            params["role"] = json!("job");
        }
        let node = by.request("agent.spawn", params).await.unwrap();
        node["id"].as_str().unwrap().to_owned()
    }
}

const TOOLS: [&str; 4] = [
    "terminal.search",
    "terminal.read",
    "terminal.snapshot",
    "terminal.screen",
];

fn params(method: &str, id: &str) -> Value {
    match method {
        "terminal.search" => json!({"id":id,"pattern":"WORD"}),
        "terminal.read" => json!({"id":id,"after":0}),
        _ => json!({"id":id}),
    }
}

async fn drafts(w: &World) -> usize {
    w.user
        .request("feedback.drafts", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .len()
}

async fn removed_terminal(w: &World) -> String {
    let parent = w.workstream("w1").await;
    let opened = w
        .user
        .request("terminal.open", json!({"workstream": parent}))
        .await
        .unwrap();
    let terminal = opened["terminal_id"].as_str().unwrap().to_owned();
    w.user
        .request("terminal.close", json!({"id": terminal}))
        .await
        .unwrap();
    terminal
}

#[tokio::test]
async fn af15_a_read_of_a_removed_terminal_records_no_call() {
    let w = World::start().await;
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w2").await;
    let reader = w.spawn(&w.user, &parent).await;
    let terminal = removed_terminal(&w).await;
    let agent = w.as_agent(&reader).await;
    for method in TOOLS {
        let err = agent
            .request(method, params(method, &terminal))
            .await
            .expect_err(method);
        assert!(err.to_string().contains("-32001"), "{method}: {err}");
        assert!(
            err.to_string()
                .contains(&format!("not found: terminal {terminal}")),
            "{method}: {err}"
        );
    }
    assert_eq!(drafts(&w).await, 0);
}

#[tokio::test]
async fn af15_a_read_of_a_terminal_never_held_and_other_failures_still_record() {
    let w = World::start().await;
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w2").await;
    let reader = w.spawn(&w.user, &parent).await;
    let agent = w.as_agent(&reader).await;
    let err = agent
        .request("terminal.screen", params("terminal.screen", "99999"))
        .await
        .expect_err("never held");
    assert!(err.to_string().contains("-32001"), "{err}");
    assert_eq!(drafts(&w).await, 1);
    agent
        .request("terminal.read", json!({"after": 0}))
        .await
        .expect_err("missing id");
    assert_eq!(drafts(&w).await, 2);
}

#[tokio::test]
async fn af28_a_read_of_a_terminal_removed_before_a_restart_records_no_call() {
    let w = World::start().await;
    let terminal = {
        let parent = w.workstream("w1").await;
        let opened = w
            .user
            .request("terminal.open", json!({"workstream": parent}))
            .await
            .unwrap();
        let id = opened["terminal_id"].as_str().unwrap().to_owned();
        w.user
            .request("terminal.close", json!({"id": id}))
            .await
            .unwrap();
        id
    };
    let w = w.restart().await;
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w2").await;
    let reader = w.spawn(&w.user, &parent).await;
    let agent = w.as_agent(&reader).await;
    for method in TOOLS {
        let err = agent
            .request(method, params(method, &terminal))
            .await
            .expect_err(method);
        assert!(err.to_string().contains("-32001"), "{method}: {err}");
        assert!(
            err.to_string()
                .contains(&format!("not found: terminal {terminal}")),
            "{method}: {err}"
        );
    }
    assert_eq!(drafts(&w).await, 0);
}

#[tokio::test]
async fn af28_a_read_of_a_terminal_never_allocated_still_records_after_a_restart() {
    let w = World::start().await;
    removed_terminal(&w).await;
    let w = w.restart().await;
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w2").await;
    let reader = w.spawn(&w.user, &parent).await;
    let agent = w.as_agent(&reader).await;
    let err = agent
        .request("terminal.screen", params("terminal.screen", "99999"))
        .await
        .expect_err("never allocated");
    assert!(err.to_string().contains("-32001"), "{err}");
    assert_eq!(drafts(&w).await, 1);
}
