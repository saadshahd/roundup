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
use std::process::Stdio;
use std::time::Duration;

struct Home {
    extensions: PathBuf,
    base: PathBuf,
    _root: tempfile::TempDir,
}

struct Project {
    daemon: rupd_harness::Rupd,
    secret: String,
}

fn manifest_settings() -> Value {
    json!([
        {"name": "alpha", "label": "Alpha", "type": "bool", "default": false},
        {"name": "many", "label": "Many", "type": "count", "default": 2},
        {"name": "where", "label": "Where", "type": "choice", "default": "mac", "choices": ["mac", "ci"]},
    ])
}

fn write_ext(extensions: &Path, folder: &str, uses: &[&str]) {
    let dir = extensions.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "name": folder,
        "module": "index.mjs",
        "permissions": [],
        "uses": uses,
        "description": "Does one thing.",
        "settings": manifest_settings(),
    });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    let module = format!(
        r#"import {{ writeFileSync }} from "node:fs";
const out = (file, value) => writeFileSync(new URL(file, import.meta.url), JSON.stringify(value));
export async function register(on, hello, $) {{
  out("settings.json", await $.settings.get());
  out("hello.json", hello);
  on("action", {{ name: "probe.{folder}", label: "Probe" }}, async () => {{
    const tried = {{}};
    for (const [name, value] of [["many", 9], ["nothing", 1], ["many", "x"]]) {{
      try {{ await $.settings.set({{ name, value }}); tried[name + ":" + typeof value] = "ok"; }}
      catch (error) {{ tried[name + ":" + typeof value] = "refused"; }}
    }}
    out("set.json", tried);
    return {{ done: true }};
  }});
}}
"#
    );
    std::fs::write(dir.join("index.mjs"), module).unwrap();
}

impl Home {
    fn new(folders: &[(&str, &[&str])]) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let extensions = base.join("home/.roundup/extensions");
        std::fs::create_dir_all(&extensions).unwrap();
        for (folder, uses) in folders {
            write_ext(&extensions, folder, uses);
        }
        Self {
            extensions,
            base,
            _root: root,
        }
    }

    fn project(&self, name: &str) -> Project {
        let project = self.base.join(name);
        let data = self.base.join(format!("data-{name}"));
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(&data).unwrap();
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let mut daemon = rupd_harness::start(&bin, &project, true, |cmd| {
            cmd.env("HOME", self.base.join("home"))
                .env("ROUNDUP_SIDECAR_DIR", self.base.join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", self.base.join("config"))
                .env("ROUNDUP_DATA_DIR", &data)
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
        Project { daemon, secret }
    }

    fn file(&self, folder: &str, file: &str) -> PathBuf {
        self.extensions.join(folder).join(file)
    }

    async fn written(&self, folder: &str, file: &str, ready: impl Fn(&Value) -> bool) -> Value {
        let path = self.file(folder, file);
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let mut last = String::new();
        for _ in 0..400 {
            tick.tick().await;
            if let Ok(text) = std::fs::read_to_string(&path) {
                last = text.clone();
                if let Ok(value) = serde_json::from_str::<Value>(&text)
                    && ready(&value)
                {
                    return value;
                }
            }
        }
        panic!("{folder}/{file} never became ready; last: {last}");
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
        self.loaded(dir).await;
        self.user()
            .await
            .request("extension.settings", json!({ "dir": dir }))
            .await
            .unwrap()
    }

    async fn loaded(&self, dir: &str) {
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..400 {
            tick.tick().await;
            let listed = self
                .user()
                .await
                .request("extension.capabilities", Value::Null)
                .await
                .unwrap();
            if listed
                .as_array()
                .unwrap()
                .iter()
                .any(|row| row["dir"] == dir)
            {
                return;
            }
        }
        panic!("{dir} never loaded");
    }

    async fn set_on(&self, dir: &str, on: bool) -> Value {
        self.loaded(dir).await;
        self.attested()
            .await
            .request("extension.setOn", json!({ "dir": dir, "on": on }))
            .await
            .unwrap()
    }

    async fn set(&self, dir: &str, name: &str, value: Value) -> Result<Value, rpc::RpcError> {
        self.loaded(dir).await;
        self.attested()
            .await
            .request(
                "extension.setSetting",
                json!({ "dir": dir, "name": name, "value": value }),
            )
            .await
    }

    async fn approve(&self, dir: &str, uses: &[&str]) {
        self.loaded(dir).await;
        self.attested()
            .await
            .request(
                "extension.approve",
                json!({ "dir": dir, "name": dir, "uses": uses }),
            )
            .await
            .unwrap();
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

fn value_of(settings: &Value, name: &str) -> Value {
    settings["settings"]
        .as_array()
        .unwrap()
        .iter()
        .find(|setting| setting["name"] == name)
        .unwrap()["value"]
        .clone()
}

#[tokio::test]
async fn hu9_settings_are_stored_per_project_per_extension() {
    let home = Home::new(&[("one", &[]), ("two", &[])]);
    let a = home.project("a");

    let read = a.settings("one").await;
    assert_eq!(read["on"], false);
    assert_eq!(value_of(&read, "many"), 2);
    assert_eq!(value_of(&read, "where"), "mac");

    a.set("one", "many", json!(5)).await.unwrap();
    a.set("one", "where", json!("ci")).await.unwrap();
    a.set("one", "alpha", json!(true)).await.unwrap();
    let read = a.settings("one").await;
    assert_eq!(value_of(&read, "many"), 5);
    assert_eq!(value_of(&read, "where"), "ci");
    assert_eq!(value_of(&read, "alpha"), true);
    assert_eq!(
        value_of(&a.settings("two").await, "many"),
        2,
        "per Extension"
    );

    let b = home.project("b");
    let read = b.settings("one").await;
    assert_eq!(value_of(&read, "many"), 2, "per Project");
    assert_eq!(value_of(&read, "where"), "mac");

    for (name, value) in [
        ("many", json!(-1)),
        ("many", json!("x")),
        ("where", json!("moon")),
        ("alpha", json!(1)),
        ("nope", json!(1)),
    ] {
        let refused = a.set("one", name, value).await.unwrap_err();
        assert_eq!(refused.code, rpc::code::INVALID_PARAMS, "{name}");
    }
    assert_eq!(value_of(&a.settings("one").await, "many"), 5);

    let agent = a.user().await;
    let refused = agent
        .request(
            "extension.setSetting",
            json!({"dir": "one", "name": "many", "value": 9}),
        )
        .await
        .unwrap_err();
    assert_eq!(refused.code, rpc::code::FORBIDDEN);
    let refused = agent
        .request("extension.setOn", json!({"dir": "one", "on": true}))
        .await
        .unwrap_err();
    assert_eq!(refused.code, rpc::code::FORBIDDEN);
    let read = a.settings("one").await;
    assert_eq!(value_of(&read, "many"), 5);
    assert_eq!(read["on"], false);
}

#[tokio::test]
async fn hu9_the_extension_reads_its_settings() {
    let home = Home::new(&[("one", &[])]);
    let a = home.project("a");
    assert!(!home.file("one", "settings.json").exists());
    a.set_on("one", true).await;
    let seen = home
        .written("one", "settings.json", |seen| seen["many"] == 2)
        .await;
    assert_eq!(seen, json!({"alpha": false, "many": 2, "where": "mac"}));

    a.set("one", "many", json!(7)).await.unwrap();
    a.set("one", "alpha", json!(true)).await.unwrap();
    a.set_on("one", false).await;
    a.set_on("one", true).await;
    let seen = home
        .written("one", "settings.json", |seen| seen["many"] == 7)
        .await;
    assert_eq!(seen, json!({"alpha": true, "many": 7, "where": "mac"}));
}

async fn capabilities_of(project: &Project, dir: &str, ready: impl Fn(&Value) -> bool) -> Value {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        let listed = project
            .user()
            .await
            .request("extension.capabilities", Value::Null)
            .await
            .unwrap();
        if let Some(row) = listed
            .as_array()
            .unwrap()
            .iter()
            .find(|row| row["dir"] == dir)
            && ready(row)
        {
            return row.clone();
        }
    }
    panic!("{dir} never listed as expected");
}

#[tokio::test]
async fn hu9_the_first_turn_on_asks_the_approval_once() {
    let home = Home::new(&[("one", &["panel"])]);
    let a = home.project("a");
    let b = home.project("b");
    let before = capabilities_of(&b, "one", |_| true).await;
    assert_eq!(before["waiting"], json!(["panel"]));
    assert_eq!(before["switch"], true);

    assert_eq!(a.set_on("one", true).await, json!({"waiting": []}));
    home.written("one", "hello.json", |hello| {
        hello["granted"] == json!(["panel"])
    })
    .await;
    assert_eq!(a.set_on("one", true).await, json!({"waiting": []}));

    let seen = capabilities_of(&b, "one", |row| row["granted"] == json!(["panel"])).await;
    assert_eq!(seen["waiting"], json!([]));
    assert_eq!(b.set_on("one", true).await, json!({"waiting": []}));
}

#[tokio::test]
async fn hu9_a_later_version_asking_more_waits_on_the_switch_row_until_approved() {
    let home = Home::new(&[("one", &["panel"])]);
    let a = home.project("a");
    a.set_on("one", true).await;
    home.written("one", "hello.json", |hello| {
        hello["granted"] == json!(["panel"])
    })
    .await;

    write_ext(&home.extensions, "one", &["panel", "agents.place"]);
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut read = a.settings("one").await;
    for _ in 0..400 {
        if read["waiting"] == json!(["agents.place"]) {
            break;
        }
        tick.tick().await;
        read = a.settings("one").await;
    }
    assert_eq!(read["waiting"], json!(["agents.place"]));
    assert_eq!(read["description"], "Does one thing.");

    a.approve("one", &["agents.place"]).await;
    assert_eq!(a.settings("one").await["waiting"], json!([]));
}

#[tokio::test]
async fn hu9_an_extension_shows_only_where_it_is_on() {
    let home = Home::new(&[("one", &["panel"])]);
    let a = home.project("a");
    a.approve("one", &["panel"]).await;
    let b = home.project("b");
    b.approve("one", &["panel"]).await;
    a.set_on("one", true).await;

    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        if a.has_mode_node("one").await && a.listed_actions().await == ["probe.one"] {
            break;
        }
    }
    assert!(a.has_mode_node("one").await);
    assert_eq!(a.listed_actions().await, ["probe.one"]);

    tokio::time::sleep(Duration::from_millis(500)).await;
    assert!(!b.has_mode_node("one").await);
    assert!(b.listed_actions().await.is_empty());

    a.set_on("one", false).await;
    for _ in 0..400 {
        tick.tick().await;
        if !a.has_mode_node("one").await && a.listed_actions().await.is_empty() {
            return;
        }
    }
    panic!("turned off, it still shows in the Project");
}

#[tokio::test]
async fn hu73_an_extension_changes_only_its_own_declared_settings() {
    let home = Home::new(&[("one", &[]), ("two", &[])]);
    let a = home.project("a");
    a.set_on("one", true).await;
    a.set_on("two", true).await;
    home.written("one", "settings.json", |seen| seen["many"] == 2)
        .await;

    a.user()
        .await
        .request("action.run", json!({"name": "probe.one"}))
        .await
        .unwrap();
    let tried = home
        .written("one", "set.json", |tried| tried.is_object())
        .await;
    assert_eq!(
        tried,
        json!({"many:number": "ok", "nothing:number": "refused", "many:string": "refused"})
    );
    assert_eq!(value_of(&a.settings("one").await, "many"), 9);
    assert_eq!(value_of(&a.settings("two").await, "many"), 2);
}
