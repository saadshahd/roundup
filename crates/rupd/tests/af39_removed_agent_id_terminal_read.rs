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

async fn probe(w: &World, reader: &str, id: &str, expect_drafts: usize) {
    let agent = w.as_agent(reader).await;
    for method in TOOLS {
        let err = agent
            .request(method, params(method, id))
            .await
            .expect_err(method);
        assert!(err.to_string().contains("-32001"), "{method}: {err}");
        assert!(
            err.to_string()
                .contains(&format!("not found: terminal {id}")),
            "{method}: {err}"
        );
    }
    assert_eq!(drafts(w).await, expect_drafts);
}

#[tokio::test]
async fn af39_a_terminal_read_given_a_removed_agents_id_records_no_call() {
    let w = World::start().await;
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w1").await;
    let reader = w.spawn(&w.user, &parent).await;
    let gone = w.spawn(&w.user, &parent).await;
    w.user
        .request("rail.remove", json!({"id": gone}))
        .await
        .unwrap();
    probe(&w, &reader, &gone, 0).await;
    let w = w.restart().await;
    probe(&w, &reader, &gone, 0).await;
}

#[tokio::test]
async fn af39_an_id_above_every_allocation_still_records() {
    let w = World::start().await;
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w1").await;
    let reader = w.spawn(&w.user, &parent).await;
    let agent = w.as_agent(&reader).await;
    let err = agent
        .request("terminal.screen", params("terminal.screen", "99999"))
        .await
        .expect_err("no such id");
    assert!(err.to_string().contains("-32001"), "{err}");
    assert_eq!(drafts(&w).await, 1);
}
