#[path = "attested.rs"]
mod attested;

use attested::Attested;
use rpc::{Client, RpcError};
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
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
    daemon: Attested,
    base: PathBuf,
    ext: PathBuf,
    _root: tempfile::TempDir,
}

impl Fx {
    async fn start() -> Self {
        let manifest =
            json!({"name": "hum", "module": "index.mjs", "permissions": [], "uses": ["panel"]});
        Self::start_with(&manifest, MODULE, &panel()).await
    }

    async fn start_with(manifest: &Value, module: &str, panel: &Value) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let name = manifest["name"].as_str().unwrap();
        let ext = base.join("home/.roundup/extensions").join(name);
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("panel.json"), panel.to_string()).unwrap();
        std::fs::write(ext.join("rup-extension.json"), manifest.to_string()).unwrap();
        std::fs::write(ext.join("index.mjs"), module).unwrap();
        let daemon = Attested::start(&base, "proj", |_| {});
        let uses: Vec<&str> = manifest["uses"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(Value::as_str)
            .collect();
        daemon.approve(name, name, &uses).await.unwrap();
        daemon.set_on(name, true).await;
        daemon
            .capabilities(name, |row| row["granted"] == manifest["uses"])
            .await;
        Self {
            daemon,
            base,
            ext,
            _root: root,
        }
    }

    fn restart(&mut self) {
        self.daemon.kill();
        self.daemon = Attested::start(&self.base, "proj", |_| {});
    }

    async fn plain(&self) -> Client {
        self.daemon.user().await
    }

    async fn app(&self) -> Client {
        self.daemon.app().await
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
        self.daemon.run("panel.show").await;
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
