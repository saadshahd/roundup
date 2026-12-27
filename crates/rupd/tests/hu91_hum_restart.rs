use crate::attested;
use attested::{Attested, fake_claude};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Duration;

struct Fx {
    daemon: Attested,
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

fn spawn(base: &Path) -> Attested {
    Attested::start(base, "proj", |command| {
        fake_claude(command, base);
        command
            .env("ROUNDUP_BUNDLED_EXTENSIONS", base.join("bundle/extensions"))
            .env_remove("GITHUB_RUN_ID");
    })
}

impl Fx {
    async fn start() -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        for dir in ["proj", "home/.roundup/extensions"] {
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
        let fx = Self {
            daemon: spawn(&base),
            base,
            _root: root,
        };
        fx.daemon.set_on("hum", true).await;
        fx
    }

    fn restart(&mut self) {
        self.daemon.kill();
        self.daemon = spawn(&self.base);
    }

    async fn agents(&self) -> Vec<String> {
        self.daemon
            .tree()
            .await
            .iter()
            .filter(|node| node["kind"] == "agent")
            .map(|node| node["name"].as_str().unwrap_or_default().to_owned())
            .collect()
    }

    fn saved(&self) -> Vec<(String, String)> {
        let mut pending = vec![self.base.join("data-proj")];
        let mut db = None;
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.file_name().is_some_and(|name| name == "project.db") {
                    db = Some(path);
                }
            }
        }
        let db = rusqlite::Connection::open(db.expect("project.db")).unwrap();
        let mut rows = db
            .prepare("SELECT key, value FROM extension_store WHERE dir LIKE '%hum' ORDER BY key")
            .unwrap();
        rows.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))
            .unwrap()
            .map(Result::unwrap)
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
        panic!("no Agent named {name}: {:?}", self.daemon.tree().await);
    }

    async fn until_hum_runs(&self) {
        let mut tick = tokio::time::interval(Duration::from_millis(100));
        for _ in 0..300 {
            let listed = self.daemon.listed_actions().await;
            if listed.iter().any(|name| name == "hum.setup") {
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
    let app = fx.daemon.app().await;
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
    let step_agent = fx
        .daemon
        .tree()
        .await
        .into_iter()
        .find(|node| {
            node["kind"] == "agent" && node["name"].as_str().is_some_and(|n| n.starts_with(&step))
        })
        .expect("step Agent after the restart");
    let app = fx.daemon.app().await;
    app.request("agent.stop", json!({"id": step_agent["id"]}))
        .await
        .unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    for _ in 0..300 {
        if fx
            .saved()
            .iter()
            .any(|(_, value)| value.contains("the Agent ended"))
        {
            return;
        }
        tick.tick().await;
    }
    panic!(
        "hum never saved a change after its step Agent ended: {:?}",
        fx.saved()
    );
}
