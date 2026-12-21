#[path = "rupd_harness.rs"]
mod rupd_harness;

use rpc::{Client, RpcError};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

const MODULE: &str = r#"import { readFileSync, appendFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
const log = (file, value) => appendFileSync(at(file), JSON.stringify(value) + "\n");
export function register(on, hello) {
  log("hello.log", hello);
  on("click", async (_$, click) => log("clicks.log", click));
  on("action", { name: "panel.show", label: "Show" }, async () => {
    const panel = JSON.parse(readFileSync(at("panel.json"), "utf8"));
    try {
      log("shown.log", await on.show(panel));
    } catch (error) {
      log("shown.log", { refused: { code: error.code, cause: error.message } });
    }
    on.health("fine");
  });
}
"#;

fn panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["note", "go"]},
            "note": {"kind": "text", "text": "hi"},
            "go": {"kind": "button", "label": "Go", "action": {"name": "do.it", "args": {"secret": "stored"}}},
        },
    })
}

struct Fx {
    daemon: rupd_harness::Rupd,
    secret: String,
    bin: PathBuf,
    base: PathBuf,
    ext: PathBuf,
    _root: tempfile::TempDir,
}

fn spawn(bin: &std::path::Path, base: &std::path::Path) -> (rupd_harness::Rupd, String) {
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
        let ext = base.join("home/.roundup/extensions/hum");
        std::fs::create_dir_all(base.join("proj")).unwrap();
        std::fs::create_dir_all(base.join("data")).unwrap();
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("panel.json"), panel().to_string()).unwrap();
        std::fs::write(
            ext.join("rup-extension.json"),
            json!({"name": "hum", "module": "index.mjs", "permissions": [], "uses": ["panel"]})
                .to_string(),
        )
        .unwrap();
        std::fs::write(ext.join("index.mjs"), MODULE).unwrap();
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let (daemon, secret) = spawn(&bin, &base);
        let fx = Self {
            daemon,
            secret,
            bin,
            base,
            ext,
            _root: root,
        };
        fx.approve().await;
        fx
    }

    async fn approve(&self) {
        let app = self.app().await;
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..400 {
            let listed = app
                .request("extension.capabilities", Value::Null)
                .await
                .unwrap();
            if listed.as_array().is_some_and(|rows| !rows.is_empty()) {
                break;
            }
            tick.tick().await;
        }
        app.request(
            "extension.approve",
            json!({"dir": "hum", "name": "hum", "uses": ["panel"]}),
        )
        .await
        .unwrap();
        self.until_granted(&app).await;
    }

    async fn until_granted(&self, app: &Client) {
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        for _ in 0..400 {
            let listed = app
                .request("extension.capabilities", Value::Null)
                .await
                .unwrap();
            if listed[0]["granted"] == json!(["panel"]) {
                return;
            }
            tick.tick().await;
        }
        panic!("panel was never granted");
    }

    fn restart(&mut self) {
        self.daemon.leave_survivors();
        let _ = self.daemon.child.kill();
        let _ = self.daemon.child.wait();
        let (daemon, secret) = spawn(&self.bin, &self.base);
        self.daemon = daemon;
        self.secret = secret;
    }

    async fn plain(&self) -> Client {
        Client::connect(&self.daemon.socket).await.unwrap()
    }

    async fn app(&self) -> Client {
        let client = self.plain().await;
        client
            .request("app.attest", json!({ "secret": self.secret }))
            .await
            .unwrap();
        client
    }

    fn lines(&self, file: &str) -> Vec<Value> {
        std::fs::read_to_string(self.ext.join(file))
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str(line).unwrap())
            .collect()
    }

    async fn until_lines(&self, file: &str, count: usize) -> Vec<Value> {
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        for _ in 0..800 {
            let lines = self.lines(file);
            if lines.len() >= count {
                return lines;
            }
            tick.tick().await;
        }
        panic!("{file} never held {count} lines: {:?}", self.lines(file));
    }

    async fn show(&self, panel: &Value) -> Value {
        std::fs::write(self.ext.join("panel.json"), panel.to_string()).unwrap();
        let before = self.lines("shown.log").len();
        let user = self.plain().await;
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..400 {
            if user
                .request("action.run", json!({"name": "panel.show"}))
                .await
                .is_ok()
            {
                break;
            }
            tick.tick().await;
        }
        self.until_lines("shown.log", before + 1)
            .await
            .pop()
            .unwrap()
    }

    async fn render(&self, panel: &Value) -> u64 {
        let shown = self.show(panel).await;
        shown["render"].as_str().unwrap().parse().unwrap()
    }

    async fn click(&self, client: &Client, render: u64) -> Result<Value, RpcError> {
        client
            .request(
                "panel.click",
                json!({"render": render.to_string(), "element": "go", "inputs": {"name": "ada"}}),
            )
            .await
    }
}

fn message(error: &RpcError) -> String {
    error.message.clone()
}
