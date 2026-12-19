#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::os::unix::fs::PermissionsExt;
use std::path::Path;
use std::process::Command;

use rpc::Client;
use serde_json::{Value, json};

const FAKE: &str = include_str!("support/fake_claude.txt");

fn git(dir: &Path, args: &[&str]) -> String {
    let out = Command::new("git")
        .current_dir(dir)
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .output()
        .unwrap();
    assert!(out.status.success(), "git {args:?}");
    String::from_utf8(out.stdout).unwrap()
}

struct Case {
    _daemon: rupd_harness::Rupd,
    dir: tempfile::TempDir,
    _data: tempfile::TempDir,
    caller: Client,
}

impl Case {
    async fn open() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        git(dir.path(), &["init", "-q", "-b", "main"]);
        git(
            dir.path(),
            &["commit", "-q", "--allow-empty", "-m", "start"],
        );
        let fake = dir.path().join("claude");
        std::fs::write(&fake, FAKE).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let rup = Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
        assert!(rup.is_file(), "cargo build -p rup first");
        let daemon = rupd_harness::start(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            dir.path(),
            true,
            |command| {
                command
                    .env("ROUNDUP_DATA_DIR", data.path())
                    .env("ROUNDUP_CLAUDE_BIN", dir.path().join("claude"))
                    .env("ROUNDUP_RUP_BIN", rup)
                    .env("ROUNDUP_SIDECAR_DIR", dir.path().join("unused-sidecar"))
                    .env("CLAUDE_CONFIG_DIR", dir.path().join("config"))
                    .stderr(std::process::Stdio::null());
            },
        );
        let user = Client::connect(&daemon.socket).await.unwrap();
        let parent = user
            .request("agent.spawn", json!({"name":"parent","cwd":dir.path()}))
            .await
            .unwrap();
        let caller = Client::connect(&daemon.socket).await.unwrap();
        caller
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":parent["id"]}}),
            )
            .await
            .unwrap();
        Self {
            _daemon: daemon,
            dir,
            _data: data,
            caller,
        }
    }

    async fn spawn(&self, name: &str, branch: &str) -> Value {
        self.caller
            .request(
                "agent.spawn",
                json!({"name":name,"cwd":self.dir.path(),"scout":true,"role":"job",
                    "worktree":{"branch":branch}}),
            )
            .await
            .unwrap()
    }

    async fn rows(&self, name: &str) -> usize {
        let tree = self.caller.request("rail.tree", ()).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .filter(|node| node["name"] == name)
            .count()
    }
}

#[tokio::test]
async fn swb11068b_a_repeated_spawn_with_the_same_name_and_branch_returns_the_first_child() {
    let case = Case::open().await;
    let _dropped = case.spawn("audit", "audit-1").await;

    let again = case.spawn("audit", "audit-1").await;

    assert_eq!(case.rows("audit").await, 1);
    assert_eq!(again["worktree"]["branch"], "audit-1");
    assert_eq!(
        git(case.dir.path(), &["worktree", "list"])
            .matches("audit-1")
            .count(),
        1
    );
    let third = case.spawn("audit", "audit-1").await;
    assert_eq!(third["id"], again["id"]);
}

#[tokio::test]
async fn swb11068b_a_different_name_starts_another_child() {
    let case = Case::open().await;
    let first = case.spawn("audit", "audit-1").await;

    let other = case.spawn("audit two", "audit-2").await;

    assert_ne!(first["id"], other["id"]);
    assert_eq!(case.rows("audit").await, 1);
    assert_eq!(case.rows("audit two").await, 1);
}
