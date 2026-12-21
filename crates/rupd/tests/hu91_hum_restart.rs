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
use std::process::{Command, Stdio};
use std::time::Duration;

struct Fx {
    daemon: rupd_harness::Rupd,
    secret: String,
    bin: PathBuf,
    base: PathBuf,
    _root: tempfile::TempDir,
}

fn hum_source() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hum")
}

fn write_bundle(bundle: &Path) {
    let source = hum_source();
    let dir = bundle.join("extensions/hum");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::copy(
        source.join("rup-extension.json"),
        dir.join("rup-extension.json"),
    )
    .unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    let built = Command::new(source.join("node_modules/.bin/esbuild"))
        .current_dir(&source)
        .args([
            "src/index.ts",
            "--bundle",
            "--platform=node",
            "--format=esm",
        ])
        .arg(format!("--outfile={}", dir.join("dist/index.js").display()))
        .output()
        .unwrap();
    assert!(built.status.success(), "{built:?}");
    let copied = Command::new("cp")
        .arg("-R")
        .arg(source.join("defaults"))
        .arg(&dir)
        .status()
        .unwrap();
    assert!(copied.success());
}

fn spawn(bin: &Path, base: &Path) -> (rupd_harness::Rupd, String) {
    let mut daemon = rupd_harness::start(bin, &base.join("proj"), true, |cmd| {
        cmd.env("HOME", base.join("home"))
            .env("ROUNDUP_BUNDLED_EXTENSIONS", base.join("bundle/extensions"))
            .env("ROUNDUP_RUP_BIN", bin.with_file_name("rup"))
            .env(
                "ROUNDUP_CLAUDE_BIN",
                Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py"),
            )
            .env("FAKE_CLAUDE_LAUNCH_LOG", base.join("launches"))
            .env_remove("GITHUB_RUN_ID")
            .env("ROUNDUP_SIDECAR_DIR", base.join("unused-sidecar"))
            .env("CLAUDE_CONFIG_DIR", base.join("config"))
            .env("ROUNDUP_DATA_DIR", base.join("data"))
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
    (daemon, secret)
}

impl Fx {
    async fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        for dir in ["proj", "data", "home/.roundup/extensions"] {
            std::fs::create_dir_all(base.join(dir)).unwrap();
        }
        write_bundle(&base.join("bundle"));
        for args in [
            &["init", "-q", "-b", "main"][..],
            &[
                "-c",
                "user.name=t",
                "-c",
                "user.email=t@t",
                "commit",
                "-q",
                "--allow-empty",
                "-m",
                "seed",
            ],
        ] {
            let done = Command::new("git")
                .args(args)
                .current_dir(base.join("proj"))
                .output()
                .unwrap();
            assert!(done.status.success(), "git {args:?}: {done:?}");
        }
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let (daemon, secret) = spawn(&bin, &base);
        let fx = Self {
            daemon,
            secret,
            bin,
            base,
            _root: root,
        };
        let app = fx.app().await;
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        rupd::test_support::within("hum extension to turn on", Duration::from_secs(30), async {
            loop {
                tick.tick().await;
                if app
                    .request("extension.setOn", json!({"dir": "hum", "on": true}))
                    .await
                    .is_ok()
                {
                    break;
                }
            }
        })
        .await;
        fx
    }

    fn restart(&mut self) {
        self.daemon.leave_survivors();
        let _ = self.daemon.child.kill();
        let _ = self.daemon.child.wait();
        let (daemon, secret) = spawn(&self.bin, &self.base);
        self.daemon = daemon;
        self.secret = secret;
    }

    async fn app(&self) -> Client {
        let client = Client::connect(&self.daemon.socket).await.unwrap();
        client
            .request("app.attest", json!({"secret": self.secret}))
            .await
            .unwrap();
        client
    }

    async fn agents(&self) -> Vec<String> {
        let tree = Client::connect(&self.daemon.socket)
            .await
            .unwrap()
            .request("rail.tree", Value::Null)
            .await
            .unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .filter(|node| node["kind"] == "agent")
            .map(|node| node["name"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    async fn settle(&self) {
        tokio::time::sleep(Duration::from_secs(2)).await;
    }

    async fn until_agent(&mut self, name: &str) {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for _ in 0..300 {
            if self.agents().await.iter().any(|agent| agent == name) {
                return;
            }
            tick.tick().await;
        }
        let tree = Client::connect(&self.daemon.socket)
            .await
            .unwrap()
            .request("rail.tree", Value::Null)
            .await
            .unwrap();
        panic!("no Agent named {name}: {tree}");
    }

    async fn until_hum_runs(&self) {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for _ in 0..300 {
            let rows = Client::connect(&self.daemon.socket)
                .await
                .unwrap()
                .request("action.userList", Value::Null)
                .await
                .unwrap();
            if rows
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["name"] == "hum.setup")
            {
                return;
            }
            tick.tick().await;
        }
        panic!("hum never listed hum.setup");
    }
}

#[tokio::test]
async fn hu91_a_daemon_restart_starts_no_second_setup_agent() {
    let mut fx = Fx::start().await;
    fx.until_agent("hum setup").await;
    for _ in 0..2 {
        fx.restart();
        fx.until_hum_runs().await;
        fx.settle().await;
        let setups = fx.agents().await;
        assert_eq!(
            setups.iter().filter(|name| *name == "hum setup").count(),
            1,
            "{setups:?}"
        );
    }
}

#[tokio::test]
async fn hu91_a_daemon_restart_restores_every_run_and_loses_no_step() {
    let mut fx = Fx::start().await;
    fx.until_agent("hum setup").await;
    let app = fx.app().await;
    let todo = app
        .request(
            "todo.create",
            json!({"title": "Mend the sprocket", "body": "Kind: fix"}),
        )
        .await
        .unwrap();
    let id = todo["id"].as_u64().unwrap();
    app.request(
        "todo.assign",
        json!({"id": id, "owner": {"kind": "ext", "id": "ext:hum", "parent": null}}),
    )
    .await
    .unwrap();
    let step = format!("#{id}");
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    let mut before = Vec::new();
    for _ in 0..300 {
        before = fx.agents().await;
        if before.iter().any(|name| name.starts_with(&step)) {
            break;
        }
        tick.tick().await;
    }
    assert!(
        before.iter().any(|name| name.starts_with(&step)),
        "no step Agent: {before:?} {:?}",
        app.request("rail.tree", Value::Null).await
    );
    tokio::time::sleep(Duration::from_secs(3)).await;
    fx.restart();
    fx.until_hum_runs().await;
    fx.settle().await;
    let mut after = fx.agents().await;
    before.sort();
    after.sort();
    assert_eq!(after, before);
}
