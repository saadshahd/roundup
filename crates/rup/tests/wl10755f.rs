#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

use serde_json::{Value, json};
use tokio::process::Command;

#[path = "common/served.rs"]
#[allow(dead_code)]
mod common;

struct Projects {
    socket: PathBuf,
    own: PathBuf,
    sibling: PathBuf,
    task: tokio::task::JoinHandle<std::io::Result<()>>,
    _dir: tempfile::TempDir,
}

impl Projects {
    fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let sibling = dir.path().join("b");
        drop(rupd::Daemon::open(&sibling).unwrap());
        let socket = dir.path().join("wl.sock");
        let task = common::serve(dir.path(), &socket);
        Self {
            own: dir.path().join(".roundup"),
            socket,
            sibling,
            task,
            _dir: dir,
        }
    }

    async fn rup(&self, args: &[&str]) -> (i32, String) {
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
        let text = String::from_utf8_lossy(&output.stdout).into_owned()
            + &String::from_utf8_lossy(&output.stderr);
        (output.status.code().unwrap(), text)
    }

    async fn own_worktrees(&self) -> Value {
        let client = rpc::Client::connect(&self.socket).await.unwrap();
        client.request("project.get", Value::Null).await.unwrap()["worktrees"].clone()
    }
}

impl Drop for Projects {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn stored(folder: &Path) -> (bool, Option<String>) {
    let db = rusqlite::Connection::open(folder.join("project.db")).unwrap();
    db.query_row(
        "SELECT worktrees_on, worktrees_check FROM settings WHERE id = 0",
        [],
        |row| Ok((row.get(0)?, row.get(1)?)),
    )
    .unwrap_or((false, None))
}

#[tokio::test]
async fn wl10755f_set_worktrees_with_project_changes_only_that_project() {
    let projects = Projects::start();
    let (code, _) = projects
        .rup(&[
            "project",
            "set-worktrees",
            "--project",
            "b",
            "--check",
            "cargo test",
        ])
        .await;
    assert_eq!(code, 0);
    assert_eq!(
        stored(&projects.sibling),
        (false, Some("cargo test".into()))
    );
    assert_eq!(
        projects.own_worktrees().await,
        json!({"on": false, "check": null})
    );
    let (code, _) = projects
        .rup(&["project", "set-worktrees", "--check", "own check"])
        .await;
    assert_eq!(code, 0);
    assert_eq!(
        projects.own_worktrees().await,
        json!({"on": false, "check": "own check"})
    );
    assert_eq!(
        stored(&projects.sibling),
        (false, Some("cargo test".into()))
    );
    assert!(projects.own.is_dir());
}

#[tokio::test]
async fn wl10755f_an_unknown_project_key_changes_nothing() {
    let projects = Projects::start();
    for key in ["nope", "../b", ".."] {
        let (code, text) = projects
            .rup(&["project", "set-worktrees", "--project", key, "--check", "x"])
            .await;
        assert_eq!(code, 1, "{key}: {text}");
        assert!(text.contains(key), "{text}");
    }
    assert_eq!(stored(&projects.sibling), (false, None));
    assert_eq!(
        projects.own_worktrees().await,
        json!({"on": false, "check": null})
    );
}

#[tokio::test]
async fn wl10755f_help_shows_the_project_flag() {
    let projects = Projects::start();
    let (code, text) = projects.rup(&["project", "set-worktrees", "--help"]).await;
    assert_eq!(code, 0);
    assert!(text.contains("--project"), "{text}");
    let (code, text) = projects
        .rup(&["api", "describe", "project.setWorktrees"])
        .await;
    assert_eq!(code, 0);
    assert!(text.contains("project"), "{text}");
}
