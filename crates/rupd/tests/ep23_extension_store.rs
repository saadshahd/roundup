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
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

fn module(prefix: &str) -> String {
    format!(
        r#"import {{ appendFileSync }} from "node:fs";
const log = (value) => appendFileSync(new URL("out.log", import.meta.url), JSON.stringify(value) + "\n");
export function register(on) {{
  on("action", {{ name: "{prefix}.write", label: "Write" }}, async ($) => {{
    try {{
      await $.store.set({{ key: "k", value: {{ kept: "{prefix}" }} }});
      log({{ wrote: true }});
    }} catch (error) {{
      log({{ failed: error.message }});
    }}
    return {{ done: true }};
  }});
  on("action", {{ name: "{prefix}.read", label: "Read" }}, async ($) => {{
    log({{ read: (await $.store.get("k")) ?? null }});
    return {{ done: true }};
  }});
}}
"#
    )
}

struct Fx {
    daemon: rupd_harness::Rupd,
    bin: PathBuf,
    base: PathBuf,
    _root: tempfile::TempDir,
}

fn spawn(bin: &std::path::Path, base: &std::path::Path) -> rupd_harness::Rupd {
    let mut daemon = rupd_harness::start(bin, &base.join("proj"), true, |cmd| {
        cmd.env("HOME", base.join("home"))
            .env("ROUNDUP_RUP_BIN", bin.with_file_name("rup"))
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
    daemon
}

impl Fx {
    async fn start(folders: &[(&str, &str)]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        std::fs::create_dir_all(base.join("proj")).unwrap();
        std::fs::create_dir_all(base.join("data")).unwrap();
        let fx_folders = base.join("home/.roundup/extensions");
        for (folder, prefix) in folders {
            let ext = fx_folders.join(folder);
            std::fs::create_dir_all(&ext).unwrap();
            std::fs::write(
                ext.join("rup-extension.json"),
                json!({"name": "same", "module": "index.mjs", "permissions": ["store"]})
                    .to_string(),
            )
            .unwrap();
            std::fs::write(ext.join("index.mjs"), module(prefix)).unwrap();
        }
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let daemon = spawn(&bin, &base);
        Self {
            daemon,
            bin,
            base,
            _root: root,
        }
    }

    fn ext(&self, folder: &str) -> PathBuf {
        self.base.join("home/.roundup/extensions").join(folder)
    }

    fn restart(&mut self) {
        self.daemon.leave_survivors();
        let _ = self.daemon.child.kill();
        let _ = self.daemon.child.wait();
        self.daemon = spawn(&self.bin, &self.base);
    }

    fn project_db(&self) -> PathBuf {
        let mut found = Vec::new();
        let mut pending = vec![self.base.join("data")];
        while let Some(dir) = pending.pop() {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    pending.push(path);
                } else if path.file_name().is_some_and(|name| name == "project.db") {
                    found.push(path);
                }
            }
        }
        assert_eq!(found.len(), 1, "{found:?}");
        found.remove(0)
    }

    fn lines(&self, folder: &str) -> Vec<Value> {
        std::fs::read_to_string(self.ext(folder).join("out.log"))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn run(&self, folder: &str, action: &str) -> Value {
        let user = Client::connect(&self.daemon.socket).await.unwrap();
        let before = self.lines(folder).len();
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..400 {
            if user
                .request("action.run", json!({"name": action}))
                .await
                .is_ok()
            {
                break;
            }
            tick.tick().await;
        }
        for _ in 0..400 {
            let lines = self.lines(folder);
            if lines.len() > before {
                return lines.last().unwrap().clone();
            }
            tick.tick().await;
        }
        panic!("{action} logged nothing");
    }
}

#[tokio::test]
async fn ep23_a_written_key_survives_a_daemon_restart() {
    let mut fx = Fx::start(&[("one", "one")]).await;
    assert_eq!(fx.run("one", "one.write").await, json!({"wrote": true}));
    fx.restart();
    assert_eq!(
        fx.run("one", "one.read").await,
        json!({"read": {"kept": "one"}})
    );
}

#[tokio::test]
async fn ep23_a_write_that_answered_survives_a_kill() {
    let mut fx = Fx::start(&[("one", "one")]).await;
    fx.run("one", "one.write").await;
    fx.restart();
    fx.restart();
    assert_eq!(
        fx.run("one", "one.read").await,
        json!({"read": {"kept": "one"}})
    );
}

#[tokio::test]
async fn ep23_a_second_folder_with_the_same_name_reads_none_of_the_keys() {
    let mut fx = Fx::start(&[("one", "one"), ("two", "two")]).await;
    fx.run("one", "one.write").await;
    fx.restart();
    assert_eq!(fx.run("two", "two.read").await, json!({"read": null}));
}

#[tokio::test]
async fn ep23_a_reload_a_restart_and_a_turn_off_keep_the_keys() {
    let mut fx = Fx::start(&[("one", "one")]).await;
    fx.run("one", "one.write").await;
    let module = fx.ext("one").join("index.mjs");
    let saved = std::fs::read_to_string(&module).unwrap();
    std::fs::write(&module, format!("{saved}// saved\n")).unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    for _ in 0..20 {
        tick.tick().await;
    }
    assert_eq!(
        fx.run("one", "one.read").await,
        json!({"read": {"kept": "one"}})
    );
    fx.restart();
    assert_eq!(
        fx.run("one", "one.read").await,
        json!({"read": {"kept": "one"}})
    );
}

#[tokio::test]
async fn ep23_removing_an_extension_deletes_only_its_keys() {
    let mut fx = Fx::start(&[("one", "one"), ("two", "two")]).await;
    fx.run("one", "one.write").await;
    fx.run("two", "two.write").await;
    std::fs::remove_dir_all(fx.ext("one")).unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(100));
    for _ in 0..30 {
        tick.tick().await;
    }
    let ext = fx.ext("one");
    std::fs::create_dir_all(&ext).unwrap();
    std::fs::write(
        ext.join("rup-extension.json"),
        json!({"name": "same", "module": "index.mjs", "permissions": ["store"]}).to_string(),
    )
    .unwrap();
    std::fs::write(ext.join("index.mjs"), module("one")).unwrap();
    assert_eq!(fx.run("one", "one.read").await, json!({"read": null}));
    fx.restart();
    assert_eq!(
        fx.run("two", "two.read").await,
        json!({"read": {"kept": "two"}})
    );
}

#[tokio::test]
async fn ep23_a_store_write_that_fails_fails_the_call() {
    let fx = Fx::start(&[("one", "one")]).await;
    fx.run("one", "one.write").await;
    let db = rusqlite::Connection::open(fx.project_db()).unwrap();
    db.execute("DELETE FROM extension_store", []).unwrap();
    db.execute_batch(
        "CREATE TRIGGER no_store BEFORE INSERT ON extension_store BEGIN SELECT RAISE(ABORT, 'disk full'); END",
    )
    .unwrap();
    let logged = fx.run("one", "one.write").await;
    assert!(
        logged["failed"].as_str().unwrap().contains("disk full"),
        "{logged}"
    );
}
