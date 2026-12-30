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

async fn writer(w: &World) -> Client {
    w.user
        .request("daemon.setReporting", json!({"automaticReports": true}))
        .await
        .unwrap();
    let parent = w.workstream("w2").await;
    let id = w.spawn(&w.user, &parent).await;
    w.as_agent(&id).await
}

async fn pad_text(w: &World, name: &str) -> String {
    w.user
        .request("pad.read", json!({"name": name}))
        .await
        .unwrap()["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn af35_a_create_of_an_existing_pad_records_no_call_and_names_the_write_tools() {
    let w = World::start().await;
    let agent = writer(&w).await;
    w.user
        .request("pad.create", json!({"name": "notes", "text": "kept"}))
        .await
        .unwrap();
    for name in ["notes", "Notes"] {
        let err = agent
            .request("pad.create", json!({"name": name, "text": "replaced"}))
            .await
            .expect_err("pad exists");
        let text = err.to_string();
        assert!(text.contains("-32003"), "{text}");
        assert!(
            text.contains("pad_write") && text.contains("pad_append"),
            "{text}"
        );
    }
    assert_eq!(drafts(&w).await, 0);
    assert_eq!(pad_text(&w, "notes").await, "kept");
}

#[tokio::test]
async fn af35_other_conflicts_and_other_create_failures_still_record() {
    let w = World::start().await;
    let agent = writer(&w).await;
    for name in ["a", "b"] {
        w.user
            .request("pad.create", json!({"name": name}))
            .await
            .unwrap();
    }
    let a = w
        .user
        .request("pad.read", json!({"name": "a"}))
        .await
        .unwrap();
    let err = agent
        .request(
            "pad.rename",
            json!({"name": "a", "newName": "b", "expectedIncarnation": a["incarnation"]}),
        )
        .await
        .expect_err("pad exists");
    assert!(!err.to_string().contains("pad_write"), "{err}");
    assert_eq!(drafts(&w).await, 1);
    agent
        .request("pad.create", json!({"name": ""}))
        .await
        .expect_err("invalid name");
    assert_eq!(drafts(&w).await, 2);
}

struct Record(Vec<&'static str>);

impl rupd::create_conflict::PadNames for Record {
    fn holds_name(&self, name: &str) -> bool {
        self.0
            .iter()
            .any(|exists| exists.eq_ignore_ascii_case(name))
    }
}

fn conflict(text: &str) -> rpc::RpcError {
    rpc::RpcError::new(rpc::code::CONFLICT, text)
}

#[tokio::test]
async fn af36_a_create_conflict_is_judged_by_the_pads_record_of_names() {
    let w = World::start().await;
    let agent = writer(&w).await;
    agent
        .request("pad.create", json!({"name": "Notes"}))
        .await
        .unwrap();
    let err = agent
        .request("pad.create", json!({"name": "nOTES"}))
        .await
        .expect_err("name held ignoring case");
    let text = err.to_string();
    assert!(text.contains("-32003"), "{text}");
    assert!(
        text.contains("pad_write") && text.contains("pad_append"),
        "{text}"
    );
    assert_eq!(drafts(&w).await, 0);
    w.user
        .request("pad.create", json!({"name": "Ghost"}))
        .await
        .unwrap();
    rusqlite::Connection::open(
        rupd::data::project_data(w._data.path(), w.dir.path())
            .unwrap()
            .join("project.db"),
    )
    .unwrap()
    .execute("DELETE FROM pad_sources", [])
    .unwrap();
    let err = agent
        .request("pad.create", json!({"name": "ghost"}))
        .await
        .expect_err("conflict with no Pad holding the name");
    let text = err.to_string();
    assert!(text.contains("-32003"), "{text}");
    assert!(
        !text.contains("pad_write") && !text.contains("pad_append"),
        "{text}"
    );
    assert_eq!(drafts(&w).await, 1);

    let empty = Record(vec![]);
    for text in ["pad exists: fresh", "something else"] {
        let (err, exists) =
            rupd::create_conflict::judge_create_conflict(&empty, "fresh", conflict(text));
        assert!(!exists, "{text}");
        assert_eq!(err.message, text);
    }
    let (err, exists) = rupd::create_conflict::judge_create_conflict(
        &Record(vec!["Notes"]),
        "notes",
        conflict("x"),
    );
    assert!(exists && err.message.contains("pad_write"));
}
