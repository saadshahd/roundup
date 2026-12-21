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
        let fake = dir.path().join("claude-fake");
        std::fs::write(&fake, FAKE).unwrap();
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let slow = dir.path().join("claude");
        std::fs::write(
            &slow,
            format!("#!/bin/sh\nsleep 1.5\nexec {} \"$@\"\n", fake.display()),
        )
        .unwrap();
        std::fs::set_permissions(&slow, std::fs::Permissions::from_mode(0o755)).unwrap();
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

    async fn spawn_unbranched(&self, name: &str) -> Value {
        self.caller
            .request(
                "agent.spawn",
                json!({"name":name,"cwd":self.dir.path(),"scout":true,"role":"job"}),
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
async fn sa11346a_a_repeated_name_without_a_branch_returns_the_first_child() {
    let case = Case::open().await;
    let (first, again, other) = {
        let call = case.spawn_unbranched("audit");
        let probe = async {
            tokio::time::sleep(std::time::Duration::from_millis(300)).await;
            let again = case.spawn_unbranched("audit").await;
            let other = case.spawn_unbranched("audit two").await;
            (again, other)
        };
        let (first, (again, other)) = tokio::join!(call, probe);
        (first, again, other)
    };

    assert_eq!(again["id"], first["id"]);
    assert_eq!(case.rows("audit").await, 1);
    assert_ne!(other["id"], first["id"]);
}
