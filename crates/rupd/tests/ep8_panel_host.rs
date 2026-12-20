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

#[tokio::test]
async fn ep8_a_show_is_answered_with_a_render_and_panel_changed() {
    let fx = Fx::start().await;
    let mut events = fx.plain().await;
    events.request("events.subscribe", json!({})).await.unwrap();
    let shown = fx.show(&panel()).await;
    let render = shown["render"].as_str().unwrap().to_owned();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.next_event())
            .await
            .unwrap()
            .unwrap();
        let event = serde_json::to_value(event).unwrap();
        if event["name"] == "panel.changed" {
            assert_eq!(event["data"]["dir"], "hum", "{event}");
            assert_eq!(event["data"]["render"], render, "{event}");
            break;
        }
    }
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(read["render"], render);
    assert_eq!(read["panel"], panel());
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..400 {
        let read = fx
            .plain()
            .await
            .request("panel.read", json!({"dir": "hum"}))
            .await
            .unwrap();
        if read["health"] == "fine" {
            return;
        }
        tick.tick().await;
    }
    panic!("the health note was not kept");
}

#[tokio::test]
async fn ep8_an_invalid_panel_is_refused_with_a_cause() {
    let fx = Fx::start().await;
    let mut dangling = panel();
    dangling["elements"]["page"]["children"] = json!(["note", "missing"]);
    let mut frame = panel();
    frame["elements"]["note"] = json!({"kind": "iframe", "src": "https://example.com"});
    let mut long = panel();
    long["elements"]["note"]["text"] = json!("x".repeat(201));
    for (bad, cause) in [
        (dangling, "missing"),
        (frame, "not one roundup draws"),
        (long, "too long"),
    ] {
        let shown = fx.show(&bad).await;
        assert_eq!(shown["refused"]["code"], "invalid", "{shown}");
        let said = shown["refused"]["cause"].as_str().unwrap();
        assert!(said.contains(cause), "{said}");
    }
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert!(read["render"].is_null(), "{read}");
}

#[tokio::test]
async fn ep8_render_ids_after_a_rupd_restart_exceed_every_earlier_one() {
    let mut fx = Fx::start().await;
    let first = fx.render(&panel()).await;
    let second = fx.render(&panel()).await;
    assert!(second > first);
    fx.restart();
    fx.until_granted(&fx.app().await).await;
    let after = fx.render(&panel()).await;
    assert!(after > second, "{after} after {second}");
}

#[tokio::test]
async fn ep8_render_ids_keep_counting_across_an_extension_restart() {
    let fx = Fx::start().await;
    let before = fx.render(&panel()).await;
    std::fs::write(fx.ext.join("index.mjs"), format!("{MODULE}// saved\n")).unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let app = fx.app().await;
    for _ in 0..400 {
        let read = app
            .request("panel.read", json!({"dir": "hum"}))
            .await
            .unwrap();
        if read["render"].is_null() {
            break;
        }
        tick.tick().await;
    }
    let after = fx.render(&panel()).await;
    assert!(after > before, "{after} after {before}");
}

#[tokio::test]
async fn ep9_a_click_on_an_unattested_connection_is_refused_and_writes_no_frame() {
    let fx = Fx::start().await;
    let render = fx.render(&panel()).await;
    let refused = fx.click(&fx.plain().await, render).await.unwrap_err();
    assert_eq!(refused.code, rpc::code::FORBIDDEN);
    assert!(message(&refused).contains("not attested"), "{refused}");
    let claimed = fx.plain().await;
    claimed
        .request(
            "daemon.identify",
            json!({"actor": {"kind": "agent", "id": "1", "parent": null}}),
        )
        .await
        .unwrap();
    assert_eq!(
        fx.click(&claimed, render).await.unwrap_err().code,
        rpc::code::FORBIDDEN
    );
    fx.click(&fx.app().await, render).await.unwrap();
    let clicks = fx.until_lines("clicks.log", 1).await;
    assert_eq!(clicks.len(), 1, "{clicks:?}");
}

#[tokio::test]
async fn ep9_a_second_click_on_one_render_is_refused_used() {
    let fx = Fx::start().await;
    let render = fx.render(&panel()).await;
    let app = fx.app().await;
    fx.click(&app, render).await.unwrap();
    let again = fx.click(&app, render).await.unwrap_err();
    assert!(message(&again).starts_with("used"), "{again}");
    assert_eq!(fx.until_lines("clicks.log", 1).await.len(), 1);
}

#[tokio::test]
async fn ep9_a_click_on_a_replaced_render_or_across_a_restart_is_refused_stale() {
    let fx = Fx::start().await;
    let old = fx.render(&panel()).await;
    let new = fx.render(&panel()).await;
    let app = fx.app().await;
    let stale = fx.click(&app, old).await.unwrap_err();
    assert!(message(&stale).starts_with("stale"), "{stale}");
    std::fs::write(fx.ext.join("index.mjs"), format!("{MODULE}// saved\n")).unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        let read = app
            .request("panel.read", json!({"dir": "hum"}))
            .await
            .unwrap();
        if read["render"].is_null() {
            break;
        }
        tick.tick().await;
    }
    let across = fx.click(&app, new).await.unwrap_err();
    assert!(message(&across).starts_with("stale"), "{across}");
    let never = fx.click(&app, new + 1000).await.unwrap_err();
    assert!(message(&never).starts_with("stale"), "{never}");
    assert!(fx.lines("clicks.log").is_empty());
}

#[tokio::test]
async fn ep9_the_click_frame_carries_the_stored_action_and_args() {
    let fx = Fx::start().await;
    let render = fx.render(&panel()).await;
    fx.app()
        .await
        .request(
            "panel.click",
            json!({
                "render": render.to_string(),
                "element": "go",
                "inputs": {"name": "ada"},
                "action": "evil.action",
                "args": {"secret": "forged"},
                "by": "agent",
            }),
        )
        .await
        .unwrap();
    let click = fx.until_lines("clicks.log", 1).await.remove(0);
    assert_eq!(click["action"], "do.it");
    assert_eq!(click["args"], json!({"secret": "stored"}));
    assert_eq!(click["inputs"], json!({"name": "ada"}));
    assert_eq!(click["render"], render.to_string());
    assert_eq!(click["element"], "go");
    assert_eq!(click["by"], "user");
    assert_eq!(click["via"], "app");
    assert!(click["id"].as_str().is_some_and(|id| !id.is_empty()));
}

#[tokio::test]
async fn ep9_no_other_path_writes_a_click_frame() {
    let fx = Fx::start().await;
    let render = fx.render(&panel()).await;
    let user = fx.plain().await;
    let ran = user.request("action.run", json!({"name": "do.it"})).await;
    assert!(ran.is_err());
    user.request("action.list", Value::Null).await.ok();
    user.request("action.run", json!({"name": "panel.show"}))
        .await
        .unwrap();
    let ext = fx.plain().await;
    ext.request(
        "daemon.identify",
        json!({"actor": {"kind": "ext", "id": "ext:hum", "parent": null}}),
    )
    .await
    .ok();
    assert!(fx.click(&ext, render).await.is_err());
    let latest = fx.show(&panel()).await["render"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    fx.click(&fx.app().await, latest).await.unwrap();
    let clicks = fx.until_lines("clicks.log", 1).await;
    assert_eq!(clicks.len(), 1, "{clicks:?}");
}

#[tokio::test]
async fn ep9_the_sdk_acts_only_on_its_newest_render_and_a_new_click_id() {
    let dir = tempfile::tempdir().unwrap();
    let base = dir.path().canonicalize().unwrap();
    std::fs::write(
        base.join("index.mjs"),
        r#"import { appendFileSync } from "node:fs";
export function register(on) {
  on("click", async (_$, click) => appendFileSync(new URL("seen.log", import.meta.url), click.id + "\n"));
  const p = { root: "r", elements: { r: { kind: "text", text: "x" } } };
  on.show(p).catch(() => {});
  on.show(p).catch(() => {});
}
"#,
    )
    .unwrap();
    let runner = include_str!("../src/extensions/runner.js");
    let mut node = std::process::Command::new("node")
        .arg("-e")
        .arg(runner)
        .arg(base.join("index.mjs"))
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut stdin = node.stdin.take().unwrap();
    let mut out = BufReader::new(node.stdout.take().unwrap());
    let mut say = |frame: Value| writeln!(stdin, "{frame}").unwrap();
    let mut next = || loop {
        let mut line = String::new();
        out.read_line(&mut line).unwrap();
        let frame = serde_json::from_str::<Value>(&line).unwrap();
        if frame["t"] == "show" {
            return frame;
        }
    };
    let click = |render: &str, id: &str| {
        json!({"t": "click", "id": id, "render": render, "element": "e", "action": "a",
               "args": {}, "inputs": {}, "by": "user", "via": "app"})
    };
    say(json!({"t": "hello", "offers": [], "granted": ["panel"], "components": []}));
    let first = next();
    assert_eq!(first["t"], "show");
    say(json!({"t": "shown", "ask": first["ask"], "render": "5"}));
    let second = next();
    assert_eq!(second["t"], "show");
    say(click("5", "early"));
    say(json!({"t": "shown", "ask": second["ask"], "render": "6"}));
    say(click("5", "old"));
    say(click("6", "c1"));
    say(click("6", "c1"));
    say(click("6", "c2"));
    let seen = base.join("seen.log");
    let mut tick = tokio::time::interval(Duration::from_millis(20));
    let mut acted = String::new();
    for _ in 0..500 {
        acted = std::fs::read_to_string(&seen).unwrap_or_default();
        if acted.contains("c2") {
            break;
        }
        tick.tick().await;
    }
    assert_eq!(acted, "c1\nc2\n");
    let _ = node.kill();
    let _ = node.wait();
}

#[tokio::test]
async fn ep10_a_show_raises_no_problem_toast_or_alert_event() {
    let fx = Fx::start().await;
    let mut events = fx.plain().await;
    events.request("events.subscribe", json!({})).await.unwrap();
    let mut bad = panel();
    bad["root"] = json!("nowhere");
    fx.show(&bad).await;
    let shown = fx.show(&panel()).await;
    let mut names = Vec::new();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(10), events.next_event())
            .await
            .unwrap()
            .unwrap();
        let event = serde_json::to_value(event).unwrap();
        let name = event["name"].as_str().unwrap().to_owned();
        let last = name == "panel.changed" && event["data"]["render"] == shown["render"];
        names.push(name);
        if last {
            break;
        }
    }
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(200), events.next_event()).await
    {
        names.push(
            serde_json::to_value(event).unwrap()["name"]
                .as_str()
                .unwrap()
                .to_owned(),
        );
    }
    for name in &names {
        for word in [
            "problem", "toast", "alert", "inbox", "badge", "message", "note",
        ] {
            assert!(!name.contains(word), "{names:?}");
        }
    }
}

fn catalogue() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["wait"]},
            "wait": {"kind": "wait-row", "icon": "git-pull-request", "title": "Review #12", "selected": true,
                     "children": ["head", "track", "fact", "value", "choice", "error", "bar", "fold"]},
            "head": {"kind": "decision-head", "question": "Approve this change?", "reason": "The owner reviews it."},
            "track": {"kind": "step-track", "steps": ["Build", "Review", "Merge"], "at": 1, "passed": [0], "tone": "amber", "label": "Step 2 of 3"},
            "fact": {"kind": "fact-row", "icon": "list-checks", "label": "Checks", "glyph": "partial", "value": "4 of 5", "mono": true, "note": "one still runs", "tone": "amber"},
            "value": {"kind": "value-chip", "text": "2h 10m", "tone": "red"},
            "choice": {"kind": "choice-row", "title": "Which parser", "run": "spike", "beat": "the old one"},
            "error": {"kind": "error-excerpt", "first": "boom", "hidden": 3, "full": "boom\nat a\nat b\nat c"},
            "bar": {"kind": "action-bar", "default": "go", "children": ["go", "again"]},
            "go": {"kind": "button", "label": "Approve", "icon": "circle-check", "action": {"name": "do.it", "args": {"secret": "stored"}}},
            "again": {"kind": "button", "label": "Retry", "icon": "rotate-ccw", "action": {"name": "do.again", "args": {}}},
            "fold": {"kind": "history-fold", "summary": "7 runs", "outcomes": ["pass", "fail", "none"], "recent": ["run 7", "run 6", "run 5"], "earlier": 4},
        },
    })
}

#[tokio::test]
async fn epc8068a_each_new_kind_with_valid_fields_is_shown() {
    let fx = Fx::start().await;
    let shown = fx.show(&catalogue()).await;
    let render = shown["render"]
        .as_str()
        .unwrap_or_else(|| panic!("{shown}"));
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(read["render"], render);
    assert_eq!(read["panel"], catalogue());
}

#[tokio::test]
async fn epc8068b_an_unknown_kind_icon_or_field_is_refused_with_a_cause() {
    let fx = Fx::start().await;
    let with = |id: &str, patch: Value| {
        let mut panel = catalogue();
        for (key, value) in patch.as_object().unwrap() {
            panel["elements"][id][key] = value.clone();
        }
        panel
    };
    for (bad, cause) in [
        (with("wait", json!({"kind": "carousel"})), "carousel"),
        (with("wait", json!({"icon": "skull"})), "skull"),
        (with("go", json!({"icon": "skull"})), "skull"),
        (with("fact", json!({"glyph": "maybe"})), "maybe"),
        (with("value", json!({"tone": "purple"})), "purple"),
        (with("fact", json!({"cost": "3 dollars"})), "cost"),
    ] {
        let shown = fx.show(&bad).await;
        let said = shown["refused"]["cause"]
            .as_str()
            .unwrap_or_else(|| panic!("{shown}"));
        assert!(said.contains(cause), "{said}");
        assert!(shown["render"].is_null(), "{shown}");
    }
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert!(read["render"].is_null(), "{read}");
}

#[tokio::test]
async fn epc8068b_a_missing_required_field_is_refused_with_a_cause() {
    let fx = Fx::start().await;
    for (id, field) in [
        ("wait", "title"),
        ("track", "label"),
        ("head", "question"),
        ("fact", "glyph"),
        ("value", "tone"),
        ("choice", "title"),
        ("error", "full"),
        ("bar", "default"),
        ("fold", "earlier"),
    ] {
        let mut bad = catalogue();
        bad["elements"][id].as_object_mut().unwrap().remove(field);
        let shown = fx.show(&bad).await;
        let said = shown["refused"]["cause"]
            .as_str()
            .unwrap_or_else(|| panic!("{shown}"));
        assert!(said.contains(field), "{id}: {said}");
        assert!(shown["render"].is_null(), "{shown}");
    }
}

#[tokio::test]
async fn epc8068c_the_first_set_still_validates_and_the_snapshot_only_grows() {
    let fx = Fx::start().await;
    let first = json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["title", "note", "row", "name", "go"]},
            "title": {"kind": "heading", "text": "Hum"},
            "note": {"kind": "text", "text": "hi"},
            "row": {"kind": "row", "title": "Wait", "since": "2m", "chip": "chip", "children": []},
            "chip": {"kind": "chip", "text": "waiting", "tone": "waiting"},
            "name": {"kind": "input", "label": "Name", "name": "name"},
            "go": {"kind": "button", "label": "Go", "action": {"name": "do.it", "args": {}}},
        },
    });
    let shown = fx.show(&first).await;
    assert!(shown["render"].is_string(), "{shown}");
}

#[tokio::test]
async fn epc8068d_hello_components_lists_the_first_set_and_the_nine() {
    let fx = Fx::start().await;
    let hello = fx.until_lines("hello.log", 1).await.remove(0);
    let components: Vec<_> = hello["components"]
        .as_array()
        .unwrap()
        .iter()
        .map(|kind| kind.as_str().unwrap())
        .collect();
    assert_eq!(
        components[..16],
        [
            "stack",
            "heading",
            "text",
            "row",
            "chip",
            "button",
            "input",
            "wait-row",
            "step-track",
            "decision-head",
            "fact-row",
            "value-chip",
            "choice-row",
            "error-excerpt",
            "action-bar",
            "history-fold",
        ]
    );
}

fn sentence_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["one", "two", "list"]},
            "one": {"kind": "heading", "text": "#3 needs you.", "tone": "amber"},
            "two": {"kind": "sentence", "parts": [
                {"text": "Running "},
                {"text": "#4", "link": "wait-4"},
                {"text": " at checking", "tone": "amber"},
            ]},
            "list": {"kind": "stack", "children": ["wait-4"]},
            "wait-4": {"kind": "wait-row", "icon": "loader-circle", "title": "#4 Title", "chip": "chip-4", "tone": "quiet", "children": ["bar"]},
            "chip-4": {"kind": "chip", "text": "checking", "tone": "pass"},
            "bar": {"kind": "action-bar", "default": "open", "children": ["open"]},
            "open": {"kind": "button", "label": "Open Agent", "action": {"name": "open", "args": {}, "open": {"agent": "a1"}}},
        },
    })
}

#[tokio::test]
async fn ep24_a_chip_a_sentence_and_a_tone_are_shown() {
    let fx = Fx::start().await;
    let shown = fx.show(&sentence_panel()).await;
    assert!(shown["render"].is_string(), "{shown}");
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(read["panel"], sentence_panel());
}

#[tokio::test]
async fn ep24_the_new_icons_are_shown_and_an_unknown_one_is_refused() {
    let fx = Fx::start().await;
    for icon in ["loader-circle", "clock", "hourglass"] {
        let mut panel = sentence_panel();
        panel["elements"]["wait-4"]["icon"] = json!(icon);
        let shown = fx.show(&panel).await;
        assert!(shown["render"].is_string(), "{icon}: {shown}");
    }
    let mut panel = sentence_panel();
    panel["elements"]["wait-4"]["icon"] = json!("skull");
    let shown = fx.show(&panel).await;
    assert!(
        shown["refused"]["cause"]
            .as_str()
            .unwrap()
            .contains("skull")
    );
}

#[tokio::test]
async fn ep24_a_button_open_action_is_shown() {
    let fx = Fx::start().await;
    assert!(fx.show(&sentence_panel()).await["render"].is_string());
    let mut panel = sentence_panel();
    panel["elements"]["open"]["action"]["open"]["agent"] = json!("");
    let shown = fx.show(&panel).await;
    assert!(shown["render"].is_null(), "{shown}");
    assert!(shown["refused"]["cause"].as_str().unwrap().contains("open"));
}

#[tokio::test]
async fn ep24_a_chip_naming_no_chip_is_refused() {
    let fx = Fx::start().await;
    let mut panel = sentence_panel();
    panel["elements"]["wait-4"]["chip"] = json!("nowhere");
    let shown = fx.show(&panel).await;
    let said = shown["refused"]["cause"].as_str().unwrap();
    assert!(
        said.contains("wait-4") && said.contains("nowhere"),
        "{said}"
    );
}

#[tokio::test]
async fn ep24_a_link_naming_no_row_is_refused() {
    let fx = Fx::start().await;
    let mut panel = sentence_panel();
    panel["elements"]["two"]["parts"][1]["link"] = json!("nowhere");
    let shown = fx.show(&panel).await;
    let said = shown["refused"]["cause"].as_str().unwrap();
    assert!(said.contains("two") && said.contains("nowhere"), "{said}");
}

#[tokio::test]
async fn ep24_hello_components_lists_sentence() {
    let fx = Fx::start().await;
    let hello = fx.until_lines("hello.log", 1).await.remove(0);
    assert!(
        hello["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|kind| kind == "sentence")
    );
}

fn chart_panel() -> Value {
    json!({
        "root": "page",
        "elements": {
            "page": {"kind": "stack", "children": ["chart"]},
            "chart": {
                "kind": "statechart",
                "states": [
                    {"id": "queued", "label": "queued", "visits": 1},
                    {"id": "checking", "label": "checking", "visits": 2, "open": {"agent": "a1"}},
                    {"id": "fixing", "label": "fixing", "visits": 1},
                ],
                "arrows": [
                    {"from": "queued", "to": "checking", "taken": true},
                    {"from": "checking", "to": "fixing", "taken": true},
                    {"from": "fixing", "to": "checking", "taken": true},
                ],
                "current": "fixing",
                "tone": "red",
            },
        },
    })
}

#[tokio::test]
async fn ep25_a_statechart_is_shown() {
    let fx = Fx::start().await;
    let shown = fx.show(&chart_panel()).await;
    assert!(shown["render"].is_string(), "{shown}");
    let read = fx
        .plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap();
    assert_eq!(read["panel"], chart_panel());
}

#[tokio::test]
async fn ep25_a_statechart_with_a_bad_reference_or_over_the_caps_is_refused() {
    let fx = Fx::start().await;
    let mut bad = Vec::new();
    let mut panel = chart_panel();
    panel["elements"]["chart"]["arrows"][0]["to"] = json!("nowhere");
    bad.push(panel);
    let mut panel = chart_panel();
    panel["elements"]["chart"]["arrows"][1]["from"] = json!("nowhere");
    bad.push(panel);
    let mut panel = chart_panel();
    panel["elements"]["chart"]["current"] = json!("nowhere");
    bad.push(panel);
    let mut panel = chart_panel();
    panel["elements"]["chart"]["states"][2]["id"] = json!("checking");
    bad.push(panel);
    let mut panel = chart_panel();
    panel["elements"]["chart"]["states"][1]["open"]["agent"] = json!("");
    bad.push(panel);
    let mut panel = chart_panel();
    let many: Vec<Value> = (0..41)
        .map(|n| json!({"id": format!("s{n}"), "label": "s", "visits": 0}))
        .collect();
    panel["elements"]["chart"]["states"] = json!(many);
    panel["elements"]["chart"]["arrows"] = json!([]);
    panel["elements"]["chart"]["current"] = Value::Null;
    bad.push(panel);
    let mut panel = chart_panel();
    panel["elements"]["chart"]["arrows"] = json!(
        (0..161)
            .map(|_| json!({"from": "queued", "to": "fixing", "taken": false}))
            .collect::<Vec<_>>()
    );
    bad.push(panel);
    for panel in bad {
        let shown = fx.show(&panel).await;
        assert!(shown["render"].is_null(), "{shown}");
        assert!(
            shown["refused"]["cause"]
                .as_str()
                .unwrap()
                .contains("chart"),
            "{shown}"
        );
    }
}

#[tokio::test]
async fn ep25_hello_components_lists_statechart() {
    let fx = Fx::start().await;
    let hello = fx.until_lines("hello.log", 1).await.remove(0);
    assert!(
        hello["components"]
            .as_array()
            .unwrap()
            .iter()
            .any(|kind| kind == "statechart")
    );
}

fn flow_panel() -> Value {
    json!({
        "root": "list",
        "elements": {
            "list": {"kind": "stack", "children": ["track", "wait-1", "line"]},
            "track": {"kind": "step-track", "steps": ["Talk", "Plan", "Build"], "at": 1, "passed": [], "skipped": [0], "tone": "accent", "label": "Agent"},
            "wait-1": {"kind": "wait-row", "icon": "clock", "title": "#1 Title", "track": "track", "children": []},
            "line": {"kind": "sentence", "parts": [
                {"text": "+41", "tone": "green", "mono": true},
                {"text": "src/a.rs", "tone": "accent"},
            ]},
        },
    })
}

async fn read_flow() -> Value {
    let fx = Fx::start().await;
    assert!(fx.show(&flow_panel()).await["render"].is_string());
    fx.plain()
        .await
        .request("panel.read", json!({"dir": "hum"}))
        .await
        .unwrap()
}

#[tokio::test]
async fn ep26_accent_and_green_shades_are_shown() {
    let fx = Fx::start().await;
    let shown = fx.show(&flow_panel()).await;
    assert!(shown["render"].is_string(), "{shown}");
}

#[tokio::test]
async fn ep26_an_unknown_shade_is_refused() {
    let fx = Fx::start().await;
    let mut panel = flow_panel();
    panel["elements"]["track"]["tone"] = json!("purple");
    let shown = fx.show(&panel).await;
    assert!(
        shown["refused"]["cause"]
            .as_str()
            .unwrap()
            .contains("purple")
    );
}

#[tokio::test]
async fn ep27_skipped_steps_are_shown() {
    let read = read_flow().await;
    assert_eq!(read["panel"]["elements"]["track"]["skipped"], json!([0]));
}

#[tokio::test]
async fn ep27_a_skipped_index_outside_the_steps_is_refused() {
    let fx = Fx::start().await;
    for skipped in [json!([3]), json!([1, 1])] {
        let mut panel = flow_panel();
        panel["elements"]["track"]["skipped"] = skipped;
        let shown = fx.show(&panel).await;
        let said = shown["refused"]["cause"].as_str().unwrap();
        assert!(said.contains("track"), "{said}");
    }
}

#[tokio::test]
async fn ep28_a_row_track_is_shown() {
    let read = read_flow().await;
    assert_eq!(read["panel"]["elements"]["wait-1"]["track"], json!("track"));
}

#[tokio::test]
async fn ep28_a_track_naming_no_step_track_is_refused() {
    let fx = Fx::start().await;
    for track in ["nowhere", "line"] {
        let mut panel = flow_panel();
        panel["elements"]["wait-1"]["track"] = json!(track);
        let shown = fx.show(&panel).await;
        let said = shown["refused"]["cause"].as_str().unwrap();
        assert!(said.contains("wait-1") && said.contains(track), "{said}");
    }
}

#[tokio::test]
async fn ep29_a_mono_part_is_shown() {
    let read = read_flow().await;
    assert_eq!(read["panel"]["elements"]["line"]["parts"][0]["mono"], true);
}
