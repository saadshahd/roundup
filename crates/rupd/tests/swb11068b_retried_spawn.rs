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
        Self::open_in(false).await
    }

    async fn open_with_slow_worktree_add() -> Self {
        Self::open_in(true).await
    }

    async fn open_in(slow: bool) -> Self {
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
        let shim = dir.path().join("shim");
        std::fs::create_dir(&shim).unwrap();
        let real = String::from_utf8(
            Command::new("sh")
                .args(["-c", "command -v git"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let pause = if slow {
            "case \"$*\" in *\"worktree add\"*) sleep 1.5;; esac"
        } else {
            ""
        };
        std::fs::write(
            shim.join("git"),
            format!("#!/bin/sh\n{pause}\nexec {} \"$@\"\n", real.trim()),
        )
        .unwrap();
        std::fs::set_permissions(shim.join("git"), std::fs::Permissions::from_mode(0o755)).unwrap();
        let path = format!(
            "{}:{}",
            shim.display(),
            std::env::var("PATH").unwrap_or_default()
        );
        let rup = Path::new(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
        assert!(rup.is_file(), "cargo build -p rup first");
        let daemon = rupd_harness::start(
            Path::new(env!("CARGO_BIN_EXE_rupd")),
            dir.path(),
            true,
            |command| {
                command
                    .env("PATH", &path)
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

#[tokio::test]
async fn swb11105_a_different_branch_while_the_first_row_is_starting_starts_another_child() {
    let case = Case::open_with_slow_worktree_add().await;
    let (first, other) = {
        let call = case.spawn("a", "x");
        let probe = async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let other = case.spawn("a", "y").await;
            let again = case.spawn("a", "x").await;
            (other, again)
        };
        let (first, (other, again)) = tokio::join!(call, probe);
        assert_ne!(first["id"], other["id"]);
        assert_eq!(other["worktree"]["branch"], "y");
        assert_eq!(again["id"], first["id"]);
        (first, other)
    };
    let tree = case.caller.request("rail.tree", ()).await.unwrap();
    let ids: Vec<&Value> = tree.as_array().unwrap().iter().map(|n| &n["id"]).collect();
    assert!(ids.contains(&&first["id"]) && ids.contains(&&other["id"]));
    assert_ne!(first["worktree"]["path"], other["worktree"]["path"]);
    assert_eq!(first["worktree"]["branch"], "x");
}
