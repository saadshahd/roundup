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
use serde_json::json;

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

async fn drafts(w: &World) -> usize {
    w.user
        .request("feedback.drafts", json!({}))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .len()
}

async fn reader(w: &World) -> Client {
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w2").await;
    let id = w.spawn(&w.user, &parent).await;
    w.as_agent(&id).await
}

#[tokio::test]
async fn af30_a_read_of_a_bare_number_records_no_call_and_names_the_other_tools() {
    let w = World::start().await;
    let agent = reader(&w).await;
    let err = agent
        .request("pad.read", json!({"name": "482"}))
        .await
        .expect_err("no such pad");
    let text = err.to_string();
    assert!(text.contains("-32001"), "{text}");
    assert!(
        text.contains("todo_get") && text.contains("terminal_screen"),
        "{text}"
    );
    assert_eq!(drafts(&w).await, 0);
}

#[tokio::test]
async fn af30_a_read_of_a_letter_name_never_kept_still_records() {
    let w = World::start().await;
    let agent = reader(&w).await;
    let err = agent
        .request("pad.read", json!({"name": "482a"}))
        .await
        .expect_err("no such pad");
    assert!(!err.to_string().contains("todo_get"), "{err}");
    assert_eq!(drafts(&w).await, 1);
}

#[tokio::test]
async fn af30_a_pad_named_by_digits_is_read() {
    let w = World::start().await;
    let agent = reader(&w).await;
    w.user
        .request("pad.create", json!({"name": "482"}))
        .await
        .unwrap();
    agent
        .request("pad.read", json!({"name": "482"}))
        .await
        .unwrap();
    assert_eq!(drafts(&w).await, 0);
}
