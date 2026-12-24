#![allow(dead_code)]

#[path = "rupd_harness.rs"]
mod rupd_harness;

use rpc::{Client, RpcError};
use serde_json::{Value, json};
use std::io::Read;
use std::path::Path;
use std::process::{Command, Stdio};
use std::time::Duration;

pub struct Attested {
    pub rupd: rupd_harness::Rupd,
    pub secret: String,
}

pub fn fake_claude(command: &mut Command, base: &Path) {
    command
        .env(
            "ROUNDUP_CLAUDE_BIN",
            Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py"),
        )
        .env("FAKE_CLAUDE_LAUNCH_LOG", base.join("launches"));
}

pub async fn written(path: &Path, ready: impl Fn(&Value) -> bool) -> Value {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut last = String::new();
    for _ in 0..400 {
        tick.tick().await;
        if let Ok(text) = std::fs::read_to_string(path) {
            last = text;
            if let Ok(value) = serde_json::from_str(&last)
                && ready(&value)
            {
                return value;
            }
        }
    }
    panic!("{} never became ready; last: {last}", path.display());
}

pub async fn written_text(path: &Path) -> String {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        if let Ok(text) = std::fs::read_to_string(path)
            && !text.is_empty()
        {
            return text;
        }
    }
    panic!("{} was never written", path.display());
}

impl Attested {
    pub fn start(base: &Path, project: &str, configure: impl FnOnce(&mut Command)) -> Self {
        let folder = base.join(project);
        let data = base.join(format!("data-{project}"));
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let rup = Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
        Self::start_with(&folder, |command| {
            command
                .env("HOME", base.join("home"))
                .env("ROUNDUP_RUP_BIN", rup)
                .env("ROUNDUP_SIDECAR_DIR", base.join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", base.join("config"))
                .env("ROUNDUP_DATA_DIR", data);
            configure(command);
        })
    }

    pub fn start_with(project: &Path, configure: impl FnOnce(&mut Command)) -> Self {
        let bin = Path::new(env!("CARGO_BIN_EXE_rupd"));
        let mut rupd = rupd_harness::start(bin, project, true, |command| {
            command.arg("--notify-bound").stdout(Stdio::piped());
            configure(command);
        });
        let mut line = [0u8; 76];
        let stdout = rupd.child.stdout.as_mut().unwrap();
        stdout.read_exact(&mut line).unwrap();
        let secret = std::str::from_utf8(&line)
            .unwrap()
            .strip_prefix("rupd-bound ")
            .and_then(|rest| rest.strip_suffix('\n'))
            .unwrap()
            .to_owned();
        Self { rupd, secret }
    }

    pub fn kill(&mut self) {
        self.rupd.leave_survivors();
        let _ = self.rupd.child.kill();
        let _ = self.rupd.child.wait();
    }

    pub async fn user(&self) -> Client {
        Client::connect(&self.rupd.socket).await.unwrap()
    }

    pub async fn app(&self) -> Client {
        let client = self.user().await;
        client
            .request("app.attest", json!({ "secret": self.secret }))
            .await
            .unwrap();
        client
    }

    pub async fn tree(&self) -> Vec<Value> {
        let tree = self.user().await.request("rail.tree", Value::Null).await;
        tree.unwrap().as_array().unwrap().clone()
    }

    pub async fn has_mode_node(&self, dir: &str) -> bool {
        let id = format!("ext:{dir}");
        self.tree().await.iter().any(|node| node["id"] == id)
    }

    pub async fn listed_actions(&self) -> Vec<String> {
        let user = self.user().await;
        let rows = user.request("action.userList", Value::Null).await.unwrap();
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    }

    pub async fn run(&self, action: &str) {
        let user = self.user().await;
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..400 {
            let ran = user.request("action.run", json!({ "name": action }));
            if ran.await.is_ok() {
                return;
            }
            tick.tick().await;
        }
        panic!("{action} was never listed");
    }

    pub async fn capabilities(&self, dir: &str, ready: impl Fn(&Value) -> bool) -> Value {
        let user = self.user().await;
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        let mut listed = Value::Null;
        for _ in 0..800 {
            tick.tick().await;
            listed = user
                .request("extension.capabilities", Value::Null)
                .await
                .unwrap();
            let rows = listed.as_array().unwrap();
            if let Some(row) = rows.iter().find(|row| row["dir"] == dir)
                && ready(row)
            {
                return row.clone();
            }
        }
        panic!("{dir} never listed as expected: {listed}");
    }

    pub async fn approve(&self, dir: &str, name: &str, uses: &[&str]) -> Result<Value, RpcError> {
        self.capabilities(dir, |_| true).await;
        self.app()
            .await
            .request(
                "extension.approve",
                json!({"dir": dir, "name": name, "uses": uses}),
            )
            .await
    }

    pub async fn settings(&self, dir: &str) -> Value {
        self.capabilities(dir, |_| true).await;
        self.user()
            .await
            .request("extension.settings", json!({ "dir": dir }))
            .await
            .unwrap()
    }

    pub async fn set_on(&self, dir: &str, on: bool) -> Value {
        self.capabilities(dir, |_| true).await;
        self.app()
            .await
            .request("extension.setOn", json!({ "dir": dir, "on": on }))
            .await
            .unwrap()
    }
}
