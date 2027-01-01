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
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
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

    async fn spawn(&self, name: &str, parent: &str) -> String {
        let node = self
            .user
            .request(
                "agent.spawn",
                json!({"name":name,"cwd":self.dir.path(),"prompt":null,"parent":parent}),
            )
            .await
            .unwrap();
        node["id"].as_str().unwrap().to_owned()
    }
}

const NAME: &str = "Fly Research: Orchestrators";
const METHODS: [&str; 7] = [
    "pad.read",
    "pad.write",
    "pad.append",
    "pad.appendSection",
    "pad.move",
    "pad.delete",
    "pad.keep",
];

fn params(method: &str, name: &str) -> Value {
    match method {
        "pad.write" | "pad.append" => json!({"name":name,"text":"x"}),
        "pad.appendSection" => json!({"name":name,"heading":"h","text":"x"}),
        "pad.move" => json!({"name":name,"to":"elsewhere"}),
        "pad.delete" => json!({"name":name,"operation":"op-1"}),
        _ => json!({"name":name}),
    }
}

async fn failure(client: &Client, method: &str, name: &str) -> String {
    client
        .request(method, params(method, name))
        .await
        .expect_err(method)
        .to_string()
}

#[tokio::test]
async fn pa42_a_pad_name_that_is_an_agents_name_says_so() {
    let w = World::start().await;
    let ws = w.workstream("w1").await;
    let agent = w.spawn(NAME, &ws).await;
    w.user
        .request("pad.create", json!({"name":"plan","text":"x"}))
        .await
        .unwrap();
    for method in METHODS {
        for typed in [NAME, &NAME.to_uppercase()] {
            let message = failure(&w.user, method, typed).await;
            assert!(message.contains("-32001"), "{method}: {message}");
            assert!(
                message.contains(&format!(
                    "; {typed} is the name of Agent {agent}, not a Pad; an Agent is read with rail.tree and its Terminal with terminal_screen, and pad.create makes a Pad; this Project only"
                )),
                "{method}: {message}"
            );
        }
    }
    let listed = w.user.request("pad.list", Value::Null).await.unwrap();
    assert_eq!(listed.as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn pa42_a_name_that_is_no_agents_keeps_pa40_and_a_live_pad_reads() {
    let w = World::start().await;
    let ws = w.workstream("w1").await;
    w.spawn("other", &ws).await;
    let message = failure(&w.user, "pad.read", "ghost").await;
    assert!(!message.contains("is the name of Agent"), "{message}");
    assert!(
        message.contains("; this Project only; to read a Pad of another Project"),
        "{message}"
    );
    w.user
        .request("pad.create", json!({"name":NAME,"text":"body"}))
        .await
        .unwrap();
    let read = w
        .user
        .request("pad.read", json!({"name":NAME}))
        .await
        .unwrap();
    assert_eq!(read["text"], "body");
}

#[tokio::test]
async fn pa42_an_agent_outside_reach_is_not_named() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    let other = w.workstream("w2").await;
    let watcher = w.spawn("watcher", &m).await;
    w.spawn(NAME, &other).await;
    let as_m = w.as_agent(&watcher).await;
    let message = failure(&as_m, "pad.read", NAME).await;
    assert!(!message.contains("is the name of Agent"), "{message}");
    assert!(message.contains("; this Project only"), "{message}");
}
