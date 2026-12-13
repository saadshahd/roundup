#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::Command;
use tokio::task::JoinHandle;

#[path = "common/served.rs"]
#[allow(dead_code)]
mod common;

struct Daemon {
    socket: PathBuf,
    task: JoinHandle<std::io::Result<()>>,
    _dir: tempfile::TempDir,
}

impl Daemon {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("i12.sock");
        let task = common::serve(dir.path(), &socket);
        Self {
            socket,
            task,
            _dir: dir,
        }
    }

    async fn rup(&self, args: &[&str]) -> i32 {
        let output = tokio::time::timeout(
            Duration::from_secs(20),
            Command::new(env!("CARGO_BIN_EXE_rup"))
                .args(args)
                .args(["--agent", "a12"])
                .env("RUPD_SOCKET", &self.socket)
                .env_remove("ROUNDUP_AGENT")
                .stdin(Stdio::null())
                .kill_on_drop(true)
                .output(),
        )
        .await
        .unwrap()
        .unwrap();
        output.status.code().unwrap()
    }

    async fn request(&self, method: &str, params: Value) {
        let client = rpc::Client::connect(&self.socket).await.unwrap();
        client.request(method, params).await.unwrap();
    }

    async fn worktrees(&self) -> Value {
        let client = rpc::Client::connect(&self.socket).await.unwrap();
        client.request("project.get", Value::Null).await.unwrap()["worktrees"].clone()
    }
}

impl Drop for Daemon {
    fn drop(&mut self) {
        self.task.abort();
    }
}

#[tokio::test]
async fn i12_a_check_alone_sets_it_with_worktrees_off() {
    let daemon = Daemon::start();
    let code = daemon
        .rup(&["project", "set-worktrees", "--check", "npm test"])
        .await;
    assert_eq!(code, 0);
    assert_eq!(
        daemon.worktrees().await,
        json!({"on": false, "check": "npm test"})
    );
}

#[tokio::test]
async fn i12_a_check_alone_leaves_worktrees_on() {
    let daemon = Daemon::start();
    daemon
        .request("project.setWorktrees", json!({"on": true}))
        .await;
    let code = daemon
        .rup(&["project", "set-worktrees", "--check", "npm test"])
        .await;
    assert_eq!(code, 0);
    assert_eq!(
        daemon.worktrees().await,
        json!({"on": true, "check": "npm test"})
    );
}

#[tokio::test]
async fn i12_on_sets_worktrees_and_off_turns_it_off() {
    let daemon = Daemon::start();
    assert_eq!(daemon.rup(&["project", "set-worktrees", "--on"]).await, 0);
    assert_eq!(daemon.worktrees().await["on"], json!(true));
    assert_eq!(
        daemon
            .rup(&["project", "set-worktrees", "--on=false"])
            .await,
        0
    );
    assert_eq!(daemon.worktrees().await["on"], json!(false));
}

#[tokio::test]
async fn i12_the_method_leaves_on_unchanged_when_omitted() {
    let daemon = Daemon::start();
    daemon
        .request("project.setWorktrees", json!({"on": true}))
        .await;
    daemon
        .request("project.setWorktrees", json!({"check": "true"}))
        .await;
    assert_eq!(
        daemon.worktrees().await,
        json!({"on": true, "check": "true"})
    );
}

#[tokio::test]
async fn i12_a_call_with_neither_flag_changes_nothing() {
    let daemon = Daemon::start();
    daemon
        .request(
            "project.setWorktrees",
            json!({"on": true, "check": "npm test"}),
        )
        .await;
    assert_eq!(daemon.rup(&["project", "set-worktrees"]).await, 0);
    assert_eq!(
        daemon.worktrees().await,
        json!({"on": true, "check": "npm test"})
    );
}
