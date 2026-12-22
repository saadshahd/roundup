#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use rpc::Client;
use serde_json::{Value, json};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

struct Home {
    base: PathBuf,
    _root: tempfile::TempDir,
}

struct Project {
    daemon: rupd_harness::Rupd,
    secret: String,
}

fn write_bundle(bundle: &Path) {
    let manifest =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/jira/rup-extension.json");
    let dir = bundle.join("extensions/jira");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::copy(manifest, dir.join("rup-extension.json")).unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(dir.join("dist/index.js"), "export function register() {}\n").unwrap();
}

impl Home {
    fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        std::fs::create_dir_all(base.join("home/.roundup/extensions")).unwrap();
        write_bundle(&base.join("bundle"));
        Self { base, _root: root }
    }

    fn project(&self, name: &str) -> Project {
        let project = self.base.join(name);
        let data = self.base.join(format!("data-{name}"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let mut daemon = rupd_harness::start(&bin, &project, true, |cmd| {
            cmd.env("HOME", self.base.join("home"))
                .env(
                    "ROUNDUP_BUNDLED_EXTENSIONS",
                    self.base.join("bundle/extensions"),
                )
                .env("ROUNDUP_SIDECAR_DIR", self.base.join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", self.base.join("config"))
                .env("ROUNDUP_DATA_DIR", &data)
                .arg("--notify-bound")
                .stdout(Stdio::piped());
        });
        let mut line = [0u8; 76];
        daemon
            .child
            .stdout
            .as_mut()
            .unwrap()
            .read_exact(&mut line)
            .unwrap();
        let secret = std::str::from_utf8(&line)
            .unwrap()
            .strip_prefix("rupd-bound ")
            .and_then(|rest| rest.strip_suffix('\n'))
            .unwrap()
            .to_owned();
        Project { daemon, secret }
    }
}

impl Project {
    async fn user(&self) -> Client {
        Client::connect(&self.daemon.socket).await.unwrap()
    }

    async fn attested(&self) -> Client {
        let client = self.user().await;
        client
            .request("app.attest", json!({ "secret": self.secret }))
            .await
            .unwrap();
        client
    }

    async fn settings(&self, dir: &str) -> Value {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..200 {
            tick.tick().await;
            if let Ok(settings) = self
                .user()
                .await
                .request("extension.settings", json!({ "dir": dir }))
                .await
            {
                return settings;
            }
        }
        panic!("{dir} was never loaded");
    }

    async fn set_on(&self, dir: &str, on: bool) -> Value {
        self.attested()
            .await
            .request("extension.setOn", json!({ "dir": dir, "on": on }))
            .await
            .unwrap()
    }

    async fn read(&self, method: &str, dir: &str) -> Value {
        let rows = self
            .user()
            .await
            .request(method, Value::Null)
            .await
            .unwrap();
        let rows = rows.as_array().unwrap();
        rows.iter().find(|row| row["dir"] == dir).unwrap().clone()
    }

    async fn has_mode_node(&self, dir: &str) -> bool {
        let tree = self
            .user()
            .await
            .request("rail.tree", Value::Null)
            .await
            .unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"] == format!("ext:{dir}"))
    }
}

#[tokio::test]
async fn jr22_bundled_jira_is_off_until_turned_on() {
    let home = Home::new();
    let a = home.project("a");
    let b = home.project("b");

    assert_eq!(a.settings("jira").await["on"], false);
    let listed = a.read("extension.list", "jira").await;
    assert_eq!(listed["source"], "bundled");
    assert_eq!(listed["on"], false);
    assert_eq!(
        a.read("extension.capabilities", "jira").await["switch"],
        true
    );
    assert!(!a.has_mode_node("jira").await);

    assert_eq!(a.set_on("jira", true).await, json!({"waiting": []}));
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        if a.has_mode_node("jira").await {
            break;
        }
    }
    assert!(a.has_mode_node("jira").await);
    b.settings("jira").await;
    assert!(!b.has_mode_node("jira").await);
}
