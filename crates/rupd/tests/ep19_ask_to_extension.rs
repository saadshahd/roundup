#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use rpc::{Client, RpcError};
use serde_json::{Value, json};
use std::io::Read;
use std::path::PathBuf;
use std::process::Stdio;
use std::time::Duration;

const MODULE: &str = r#"import { readFileSync, appendFileSync } from "node:fs";
const at = (file) => new URL(file, import.meta.url);
const log = (file, value) => appendFileSync(at(file), JSON.stringify(value) + "\n");
export function register(on, hello) {
  log("hello.log", hello);
  on("ask", async (_$, ask) => log("asks.log", ask));
  on("click", async (_$, click) => log("clicks.log", click));
  on("action", { name: "todo.ask", label: "Ask" }, async ($, _click, args) => {
    const todo = JSON.parse(readFileSync(at("todo.json"), "utf8"));
    try {
      await $.todos.ask({ id: todo.id, text: "Which plan?", choices: ["first", "second"] });
    } catch (error) {
      log("todo-ask.log", { refused: error.message });
    }
  });
  on("action", { name: "ext.die", label: "Die" }, async () => process.exit(0));
  on("action", { name: "panel.show", label: "Show" }, async () => {
    const panel = JSON.parse(readFileSync(at("panel.json"), "utf8"));
    try {
      log("shown.log", await on.show(panel));
    } catch (error) {
      log("shown.log", { refused: { code: error.code, cause: error.message } });
    }
  });
}
"#;

fn panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["note", "go", "note-it"]},
            "note": {"kind": "text", "text": "hi"},
            "go": {"kind": "button", "label": "Go", "action": {"name": "do.it", "args": {"secret": "stored"}}},
            "note-it": {"kind": "button", "label": "Write a note", "action": {"name": "ask", "args": {}, "ask": {"item": "140"}}},
        },
    })
}

struct Fx {
    daemon: rupd_harness::Rupd,
    secret: String,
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
    async fn start(uses: &[&str]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let ext = base.join("home/.roundup/extensions/echo");
        std::fs::create_dir_all(base.join("proj")).unwrap();
        std::fs::create_dir_all(base.join("data")).unwrap();
        std::fs::create_dir_all(&ext).unwrap();
        std::fs::write(ext.join("panel.json"), panel().to_string()).unwrap();
        std::fs::write(
            ext.join("rup-extension.json"),
            json!({"name": "echo", "module": "index.mjs", "permissions": ["todos"], "uses": uses})
                .to_string(),
        )
        .unwrap();
        std::fs::write(ext.join("index.mjs"), MODULE).unwrap();
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let (daemon, secret) = spawn(&bin, &base);
        let fx = Self {
            daemon,
            secret,
            ext,
            _root: root,
        };
        fx.approve(uses).await;
        fx
    }

    async fn approve(&self, uses: &[&str]) {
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
            json!({"dir": "echo", "name": "echo", "uses": uses}),
        )
        .await
        .unwrap();
        self.until_granted(&app, uses).await;
    }

    async fn until_granted(&self, app: &Client, uses: &[&str]) {
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        for _ in 0..400 {
            let listed = app
                .request("extension.capabilities", Value::Null)
                .await
                .unwrap();
            if listed[0]["granted"] == json!(uses) {
                return;
            }
            tick.tick().await;
        }
        panic!("{uses:?} was never granted");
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

fn asks(fx: &Fx) -> Vec<Value> {
    fx.lines("asks.log")
}

impl Fx {
    async fn sent(&self, client: &Client, text: &str) -> Value {
        client
            .request("ask.send", json!({"text": text}))
            .await
            .unwrap();
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        for _ in 0..400 {
            let listed = client.request("ask.list", Value::Null).await.unwrap();
            let part = listed[0]["parts"][0].clone();
            if listed[0]["text"] == text && part["state"] != "placing" {
                return part;
            }
            tick.tick().await;
        }
        panic!("{text:?} never left placing");
    }
}

#[tokio::test]
async fn ep19_an_ask_to_a_mode_reaches_its_extension() {
    let fx = Fx::start(&["panel", "asks"]).await;
    let app = fx.app().await;
    let part = fx.sent(&app, "@echo #140 tighten the plan").await;
    assert_eq!(part["state"], "typed", "{part}");
    assert_eq!(part["placement"]["kind"], "extension");
    assert_eq!(part["text"], "tighten the plan");
    let part = fx.sent(&app, "tighten the plan @echo #140").await;
    assert_eq!(part["state"], "typed", "{part}");
    let part = fx.sent(&app, "@echo a new item").await;
    assert_eq!(part["state"], "typed", "{part}");
    let frames = fx.until_lines("asks.log", 3).await;
    for frame in &frames[..2] {
        assert_eq!(frame["t"], "ask");
        assert_eq!(frame["text"], "tighten the plan");
        assert_eq!(frame["item"], "140");
        assert_eq!(frame["by"], "user");
        assert_eq!(frame["via"], "app");
    }
    assert_ne!(frames[0]["id"], frames[1]["id"]);
    assert_eq!(frames[2]["text"], "a new item");
    assert!(frames[2].get("item").is_none(), "{}", frames[2]);
}

#[tokio::test]
async fn ep19_only_an_attested_ask_reaches_an_extension() {
    let fx = Fx::start(&["panel", "asks"]).await;
    let part = fx.sent(&fx.plain().await, "@echo #140 hello").await;
    assert_eq!(part["state"], "failed", "{part}");
    assert!(
        part["reason"].as_str().unwrap().contains("attested"),
        "{part}"
    );
    let app = fx.app().await;
    let _ = app.request("action.run", json!({"name": "ext.die"})).await;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..400 {
        let tree = app.request("rail.tree", Value::Null).await.unwrap();
        if tree
            .as_array()
            .unwrap()
            .iter()
            .any(|n| n["id"] == "ext:echo" && n["state"] == "stopped")
        {
            break;
        }
        tick.tick().await;
    }
    let part = fx.sent(&app, "@echo #140 hello").await;
    assert_eq!(part["state"], "failed", "{part}");
    assert!(
        part["reason"].as_str().unwrap().contains("not running"),
        "{part}"
    );
    assert!(asks(&fx).is_empty(), "{:?}", asks(&fx));
}

#[tokio::test]
async fn ep19_an_extension_not_granted_asks_is_sent_none() {
    let fx = Fx::start(&["panel"]).await;
    let part = fx.sent(&fx.app().await, "@echo #140 hello").await;
    assert_eq!(part["state"], "failed", "{part}");
    assert!(part["reason"].as_str().unwrap().contains("asks"), "{part}");
    assert!(asks(&fx).is_empty());
}

#[tokio::test]
async fn ep19_no_other_path_writes_an_ask_frame() {
    let fx = Fx::start(&["panel", "asks"]).await;
    let user = fx.plain().await;
    user.request("action.run", json!({"name": "panel.show"}))
        .await
        .unwrap();
    let agent = fx.plain().await;
    agent
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": "1", "parent": null}}),
        )
        .await
        .ok();
    let refused = agent
        .request("ask.send", json!({"text": "@echo #140 hi"}))
        .await;
    assert!(refused.is_err(), "{refused:?}");
    let ran = user.request("action.run", json!({"name": "ask"})).await;
    assert!(ran.is_err());
    let part = fx.sent(&fx.app().await, "@echo #140 hi").await;
    assert_eq!(part["state"], "typed", "{part}");
    assert_eq!(fx.until_lines("asks.log", 1).await.len(), 1);
    tokio::time::sleep(Duration::from_millis(300)).await;
    assert_eq!(asks(&fx).len(), 1);
}

#[tokio::test]
async fn ep20_a_button_may_open_the_ask_bar() {
    let granted = Fx::start(&["panel", "asks"]).await;
    let render = granted.render(&panel()).await;
    let app = granted.app().await;
    let read = app
        .request("panel.read", json!({"dir": "echo"}))
        .await
        .unwrap();
    assert_eq!(
        read["panel"]["elements"]["note-it"]["action"]["ask"],
        json!({"item": "140"})
    );
    let pressed = app
        .request(
            "panel.click",
            json!({"render": render.to_string(), "element": "note-it", "inputs": {}}),
        )
        .await;
    assert!(pressed.is_err());
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(granted.lines("clicks.log").is_empty());
    granted.click(&app, render).await.unwrap();
    assert_eq!(granted.until_lines("clicks.log", 1).await.len(), 1);

    let without = Fx::start(&["panel"]).await;
    let shown = without.show(&panel()).await;
    assert_eq!(shown["refused"]["code"], "forbidden", "{shown}");
    assert!(shown["refused"]["cause"].as_str().unwrap().contains("asks"));
}

#[tokio::test]
async fn ep21_asks_is_offered_and_granted_by_approval() {
    let fx = Fx::start(&["panel", "asks"]).await;
    let hellos = fx.lines("hello.log");
    assert!(
        hellos
            .iter()
            .all(|hello| hello["offers"].as_array().unwrap().contains(&json!("asks")))
    );
    assert_eq!(hellos.first().unwrap()["granted"], json!([]));
    assert_eq!(hellos.last().unwrap()["granted"], json!(["panel", "asks"]));
    let narrow = Fx::start(&["panel"]).await;
    std::fs::write(
        narrow.ext.join("rup-extension.json"),
        json!({"name": "echo", "module": "index.mjs", "permissions": [], "uses": ["panel", "asks"]})
            .to_string(),
    )
    .unwrap();
    let app = narrow.app().await;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..400 {
        let listed = app
            .request("extension.capabilities", Value::Null)
            .await
            .unwrap();
        if listed[0]["asked"] == json!(["panel", "asks"]) {
            assert_eq!(listed[0]["granted"], json!(["panel"]), "{listed}");
            assert_eq!(listed[0]["waiting"], json!(["asks"]));
            return;
        }
        tick.tick().await;
    }
    panic!("the widened manifest was never read");
}

async fn asked_todo(fx: &Fx, app: &Client) -> u64 {
    let todo = app
        .request("todo.create", json!({"title": "plan"}))
        .await
        .unwrap();
    let id = todo["id"].as_u64().unwrap();
    app.request(
        "todo.assign",
        json!({"id": id, "owner": {"kind": "ext", "id": "ext:echo", "parent": null}}),
    )
    .await
    .unwrap();
    std::fs::write(fx.ext.join("todo.json"), json!({"id": id}).to_string()).unwrap();
    app.request("action.run", json!({"name": "todo.ask"}))
        .await
        .unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..400 {
        let thread = app
            .request("todo.comments", json!({"id": id}))
            .await
            .unwrap();
        if thread.as_array().is_some_and(|rows| !rows.is_empty()) {
            return id;
        }
        tick.tick().await;
    }
    panic!(
        "the question was never posted: {:?}",
        fx.lines("todo-ask.log")
    );
}

#[tokio::test]
async fn hu7_an_ask_naming_the_todo_answers_its_open_question() {
    let fx = Fx::start(&["panel", "asks", "todos.own"]).await;
    let app = fx.app().await;
    let id = asked_todo(&fx, &app).await;
    let part = fx
        .sent(&app, &format!("@echo #{id} use the second plan"))
        .await;
    assert_eq!(part["state"], "typed", "{part}");
    let thread = app
        .request("todo.comments", json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(thread[1]["body"], "use the second plan");
    assert_eq!(thread[0]["question"]["open"], false);
    let todo = app.request("todo.get", json!({"id": id})).await.unwrap();
    assert_eq!(todo["owner"]["id"], "ext:echo");
    assert!(asks(&fx).is_empty(), "{:?}", asks(&fx));
    let part = fx.sent(&app, &format!("@echo #{id} again")).await;
    assert_eq!(part["state"], "typed", "{part}");
    assert_eq!(
        fx.until_lines("asks.log", 1).await[0]["item"],
        json!(id.to_string())
    );
}

#[tokio::test]
async fn hu7_an_unattested_ask_answers_nothing() {
    let fx = Fx::start(&["panel", "asks", "todos.own"]).await;
    let app = fx.app().await;
    let id = asked_todo(&fx, &app).await;
    let part = fx
        .sent(
            &fx.plain().await,
            &format!("@echo #{id} use the second plan"),
        )
        .await;
    assert_eq!(part["state"], "failed", "{part}");
    let thread = app
        .request("todo.comments", json!({"id": id}))
        .await
        .unwrap();
    assert_eq!(thread.as_array().unwrap().len(), 1);
    assert_eq!(thread[0]["question"]["open"], true);
}

fn answer_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["go"]},
            "go": {"kind": "button", "label": "Second", "action": {"name": "answer", "args": {}, "answer": {"todo": 7, "choice": "second"}}},
        },
    })
}

#[tokio::test]
async fn hu7_an_answer_button_calls_todo_answer_and_no_click() {
    let fx = Fx::start(&["panel", "asks", "todos.own"]).await;
    let render = fx.render(&answer_panel()).await;
    let app = fx.app().await;
    let err = fx.click(&app, render).await.unwrap_err();
    assert!(err.message.contains("todo.answer"), "{err:?}");
    assert!(fx.lines("clicks.log").is_empty());
}

#[tokio::test]
async fn hu7_a_show_holding_an_answer_button_is_refused_without_todos_own() {
    let fx = Fx::start(&["panel", "asks"]).await;
    let shown = fx.show(&answer_panel()).await;
    assert_eq!(shown["refused"]["code"], "forbidden", "{shown}");
    assert!(
        shown["refused"]["cause"]
            .as_str()
            .unwrap()
            .contains("todos.own"),
        "{shown}"
    );
}
