use crate::attested::Attested;
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

const MODULE: &str = r#"import { appendFileSync, existsSync, writeFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
export function register(on) {
  appendFileSync(at("starts"), "start\n");
  if (existsSync(at("refuse"))) throw new Error("not ready");
  writeFileSync(at("pid"), String(process.pid));
  on("action", { name: "shipped.noop", label: "Noop" }, async () => {});
}
"#;

struct Fx {
    daemon: Attested,
    dir: PathBuf,
    _root: tempfile::TempDir,
}

impl Fx {
    async fn turned_on(files: &[&str]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let bundled = base.join("bundle/extensions");
        let dir = bundled.join("shipped");
        std::fs::create_dir_all(&dir).unwrap();
        let manifest = json!({ "name": "shipped", "module": "index.mjs", "permissions": [], "uses": ["service"] });
        std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
        std::fs::write(dir.join("index.mjs"), MODULE).unwrap();
        for file in files {
            std::fs::write(dir.join(file), "").unwrap();
        }
        let daemon = Attested::start(&base, "proj", |command| {
            command.env("ROUNDUP_BUNDLED_EXTENSIONS", &bundled);
        });
        daemon.set_on("shipped", true).await;
        Self {
            daemon,
            dir,
            _root: root,
        }
    }

    fn starts(&self) -> usize {
        std::fs::read_to_string(self.dir.join("starts")).map_or(0, |text| text.lines().count())
    }

    async fn supervision(&self) -> Option<String> {
        let tree = self.daemon.tree().await;
        let node = tree.into_iter().find(|node| node["id"] == "ext:shipped")?;
        node["supervision"].as_str().map(str::to_owned)
    }

    async fn reads(&self, starts: usize, line: &str) {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..200 {
            let read = self.supervision().await.unwrap_or_default();
            if self.starts() == starts && read.contains(line) {
                return;
            }
            tick.tick().await;
        }
        panic!(
            "{} starts, and it reads {:?}",
            self.starts(),
            self.supervision().await
        );
    }
}

#[tokio::test]
async fn jr32_a_bundled_extension_whose_process_ends_starts_again() {
    let fx = Fx::turned_on(&[]).await;
    fx.reads(1, "Running").await;
    let pid = std::fs::read_to_string(fx.dir.join("pid")).unwrap();
    let killed = std::process::Command::new("kill")
        .args(["-9", &pid])
        .status();
    assert!(killed.unwrap().success());
    fx.reads(2, "Running").await;
}

#[tokio::test]
async fn jr32_a_bundled_extension_whose_first_start_failed_starts_again() {
    let fx = Fx::turned_on(&["refuse"]).await;
    fx.reads(1, "not ready").await;
    std::fs::remove_file(fx.dir.join("refuse")).unwrap();
    fx.reads(2, "Running").await;
}

#[tokio::test]
async fn jr32_restart_starts_a_bundled_extension_again() {
    let fx = Fx::turned_on(&[]).await;
    fx.reads(1, "Running").await;
    let app = fx.daemon.app().await;
    let answer: Value = app
        .request("extension.restart", json!({ "dir": "shipped" }))
        .await
        .unwrap();
    assert!(answer.is_object() || answer.is_null(), "{answer}");
    fx.reads(2, "Running").await;
}
