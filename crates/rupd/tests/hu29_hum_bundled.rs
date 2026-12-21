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
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

struct Home {
    base: PathBuf,
    _root: tempfile::TempDir,
}

struct Project {
    daemon: rupd_harness::Rupd,
    secret: String,
}

fn hum_manifest() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hum/rup-extension.json")
}

fn write_bundle(bundle: &Path) {
    let dir = bundle.join("extensions/hum");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::copy(hum_manifest(), dir.join("rup-extension.json")).unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    std::fs::write(
        dir.join("dist/index.js"),
        r#"export function register(on) {
  on("action", { name: "probe.hum", label: "Probe" }, async () => ({ done: true }));
}
"#,
    )
    .unwrap();
}

impl Home {
    fn new() -> Self {
        Self::with(write_bundle)
    }

    fn with(bundle: impl FnOnce(&Path)) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        std::fs::create_dir_all(base.join("home/.roundup/extensions")).unwrap();
        bundle(&base.join("bundle"));
        Self { base, _root: root }
    }

    fn project(&self, name: &str) -> Project {
        self.project_with(name, |_| {})
    }

    fn project_with(&self, name: &str, configure: impl FnOnce(&mut Command)) -> Project {
        let project = self.base.join(name);
        let data = self.base.join(format!("data-{name}"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let mut daemon = rupd_harness::start(&bin, &project, true, |cmd| {
            cmd.env("HOME", self.base.join("home"))
                .env(
                    "ROUNDUP_BUNDLED_EXTENSIONS",
                    self.base.join("bundle/extensions"),
                )
                .env("ROUNDUP_SIDECAR_DIR", self.base.join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", self.base.join("config"))
                .env("ROUNDUP_DATA_DIR", &data)
                .arg("--notify-bound")
                .stdout(Stdio::piped());
            configure(cmd);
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
        Project { daemon, secret }
    }
}

impl Project {
    async fn user(&self) -> Client {
        Client::connect(&self.daemon.socket).await.unwrap()
    }

    async fn attested(&self) -> Client {
        let client = self.user().await;
        client
            .request("app.attest", json!({ "secret": self.secret }))
            .await
            .unwrap();
        client
    }

    async fn settings(&self, dir: &str) -> Value {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..200 {
            tick.tick().await;
            if let Ok(settings) = self
                .user()
                .await
                .request("extension.settings", json!({ "dir": dir }))
                .await
            {
                return settings;
            }
        }
        panic!("{dir} was never loaded");
    }

    async fn set_on(&self, dir: &str, on: bool) -> Value {
        self.attested()
            .await
            .request("extension.setOn", json!({ "dir": dir, "on": on }))
            .await
            .unwrap()
    }

    async fn listed_actions(&self) -> Vec<String> {
        let rows = self
            .user()
            .await
            .request("action.userList", Value::Null)
            .await
            .unwrap();
        rows.as_array()
            .unwrap()
            .iter()
            .map(|row| row["name"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn has_mode_node(&self, dir: &str) -> bool {
        let tree = self
            .user()
            .await
            .request("rail.tree", Value::Null)
            .await
            .unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .any(|node| node["id"] == format!("ext:{dir}"))
    }
}

#[tokio::test]
async fn hu29_rupd_loads_the_bundled_hum() {
    let home = Home::new();
    let project = home.project("a");
    let settings = project.settings("hum").await;
    assert_eq!(settings["dir"], "hum");
    assert_eq!(settings["on"], false);
    assert!(!project.has_mode_node("hum").await);
}

#[tokio::test]
async fn hu29_hum_runs_only_where_it_is_on() {
    let home = Home::new();
    let a = home.project("a");
    let b = home.project("b");

    a.settings("hum").await;
    assert_eq!(a.set_on("hum", true).await, json!({"waiting": []}));
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        if a.has_mode_node("hum").await && a.listed_actions().await == ["probe.hum"] {
            break;
        }
    }
    assert!(a.has_mode_node("hum").await);
    assert_eq!(a.listed_actions().await, ["probe.hum"]);
    assert_eq!(a.set_on("hum", true).await, json!({"waiting": []}));

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!b.has_mode_node("hum").await);
    assert!(b.listed_actions().await.is_empty());
}

const BOUND: Duration = Duration::from_secs(30);

const FAKE: &str = r#"#!/usr/bin/env python3
import json, os, subprocess, sys, time, tty
if sys.argv[1:2] == ['--version']:
    print('2.1.300 (Claude Code)'); sys.exit(0)
if sys.argv[1:3] == ['plugin', 'list']:
    print('[]'); sys.exit(0)
if sys.argv[1:3] == ['plugin', 'test']:
    print('Q11 runtime hook closure: 1 pass'); sys.exit(0)
tty.setraw(0)
settings = json.load(open(sys.argv[sys.argv.index('--settings') + 1]))
def hook(event, fields):
    fields['hook_event_name'] = event
    for group in settings['hooks'][event]:
        for item in group['hooks']:
            subprocess.run(item['command'], shell=True, input=json.dumps(fields), text=True, check=True, stdout=subprocess.DEVNULL)
hook('SessionStart', {'session_id': '11111111-1111-4111-8111-111111111111', 'source': 'startup'})
hook('UserPromptSubmit', {'prompt': 'work'})
print('TURN', flush=True)
while True:
    time.sleep(1)
"#;

fn git(dir: &Path, args: &[&str]) {
    let done = Command::new("git")
        .args(["-c", "user.name=t", "-c", "user.email=t@t"])
        .args(args)
        .current_dir(dir)
        .output()
        .unwrap();
    assert!(done.status.success(), "git {args:?}: {done:?}");
}

fn write_real_bundle(bundle: &Path) {
    let source = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hum");
    let dir = bundle.join("extensions/hum");
    std::fs::create_dir_all(dir.join("dist")).unwrap();
    std::fs::copy(
        source.join("rup-extension.json"),
        dir.join("rup-extension.json"),
    )
    .unwrap();
    std::fs::write(dir.join("package.json"), r#"{"type":"module"}"#).unwrap();
    copy_all(&source.join("defaults"), &dir.join("defaults"));
    let built = Command::new(source.join("node_modules/.bin/esbuild"))
        .args([
            "src/index.ts",
            "--bundle",
            "--platform=node",
            "--format=esm",
        ])
        .arg(format!("--outfile={}", dir.join("dist/index.js").display()))
        .current_dir(&source)
        .output()
        .unwrap();
    assert!(
        built.status.success(),
        "esbuild failed (run pnpm install): {built:?}"
    );
}

fn copy_all(from: &Path, to: &Path) {
    std::fs::create_dir_all(to).unwrap();
    for entry in std::fs::read_dir(from).unwrap() {
        let entry = entry.unwrap();
        let target = to.join(entry.file_name());
        if entry.file_type().unwrap().is_dir() {
            copy_all(&entry.path(), &target);
        } else {
            std::fs::copy(entry.path(), target).unwrap();
        }
    }
}

async fn until<T>(what: &str, mut probe: impl AsyncFnMut() -> Option<T>) -> T {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tokio::time::timeout(BOUND, async {
        loop {
            tick.tick().await;
            if let Some(found) = probe().await {
                return found;
            }
        }
    })
    .await
    .unwrap_or_else(|_| panic!("never saw {what}"))
}

async fn questions(user: &Client, id: u64) -> Vec<Value> {
    let comments = user
        .request("todo.comments", json!({"id": id}))
        .await
        .unwrap();
    comments
        .as_array()
        .unwrap()
        .iter()
        .filter(|comment| {
            comment["question"].is_object() && comment["body"] == "Which kind of work is this?"
        })
        .cloned()
        .collect()
}

fn log(home: &Home) -> String {
    std::fs::read_to_string(home.base.join("home/.roundup/extension-logs/hum.log"))
        .unwrap_or_default()
}

#[tokio::test]
async fn hu95_a_real_daemon_draws_the_panel_and_one_answer_starts_the_kind() {
    let home = Home::with(write_real_bundle);
    let claude = home.base.join("claude");
    std::fs::write(&claude, FAKE).unwrap();
    std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
    let folder = home.base.join("a");
    std::fs::create_dir_all(&folder).unwrap();
    git(&folder, &["init", "-q", "-b", "main"]);
    std::fs::write(folder.join("README.md"), "x").unwrap();
    git(&folder, &["add", "."]);
    git(&folder, &["commit", "-q", "-m", "first"]);
    let rup = PathBuf::from(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
    let project = home.project_with("a", |cmd| {
        cmd.env("ROUNDUP_CLAUDE_BIN", &claude)
            .env("ROUNDUP_RUP_BIN", &rup);
    });
    project.settings("hum").await;
    project
        .attested()
        .await
        .request(
            "extension.setSetting",
            json!({ "dir": "hum", "name": "defaultKind", "value": "Ask" }),
        )
        .await
        .unwrap();
    project.set_on("hum", true).await;
    let user = project.user().await;
    let app = project.attested().await;
    until("hum running", async || {
        project.has_mode_node("hum").await.then_some(())
    })
    .await;

    let todo = user
        .request("todo.create", json!({"title": "talk to me"}))
        .await
        .unwrap();
    let id = todo["id"].as_u64().unwrap();
    user.request(
        "todo.assign",
        json!({"id": id, "owner": {"kind": "ext", "id": "ext:hum", "parent": null}}),
    )
    .await
    .unwrap();

    until("the kind question", async || {
        (questions(&user, id).await.len() == 1).then_some(())
    })
    .await;
    let asked = questions(&user, id).await;
    let choices = asked[0]["question"]["choices"].clone();
    assert!(
        choices.as_array().unwrap().contains(&json!("docs")),
        "{choices}"
    );

    user.request("todo.answer", json!({"id": id, "choice": "docs"}))
        .await
        .unwrap();

    until("hum's step Agent", async || {
        let tree = user.request("rail.tree", json!({})).await.ok()?;
        tree.as_array()?
            .iter()
            .any(|n| {
                n["kind"] == "agent"
                    && n["parent"] == "ext:hum"
                    && n["name"]
                        .as_str()
                        .is_some_and(|name| name.contains("talk to me"))
            })
            .then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(questions(&user, id).await.len(), 1, "one kind question");

    let panel = until("hum's panel", async || {
        let read = app
            .request("panel.read", json!({"dir": "hum"}))
            .await
            .ok()?;
        let elements = &read["panel"]["elements"];
        (elements[format!("wait-{id}-chip")].is_object()
            && elements[format!("wait-{id}-track")].is_object())
        .then_some(read)
    })
    .await;
    let elements = &panel["panel"]["elements"];
    assert_eq!(elements[format!("wait-{id}")]["kind"], "wait-row");
    assert!(
        elements[format!("wait-{id}-chip")].is_object(),
        "{elements}"
    );
    assert_eq!(
        elements[format!("wait-{id}-track")]["kind"],
        "step-track",
        "{elements}"
    );
    assert!(
        !log(&home).contains("could not draw"),
        "hum.log:\n{}",
        log(&home)
    );
}
