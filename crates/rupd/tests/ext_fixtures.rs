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
use sha2::{Digest, Sha256};
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;

fn fixtures() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/extensions")
}

fn files(dir: &Path, base: &Path, into: &mut Vec<(String, PathBuf)>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            files(&path, base, into);
        } else {
            let relative = path.strip_prefix(base).unwrap();
            let relative: Vec<_> = relative.iter().map(|part| part.to_string_lossy()).collect();
            into.push((relative.join("/"), path));
        }
    }
}

fn hash6(folder: &Path) -> String {
    let mut listed = Vec::new();
    files(folder, folder, &mut listed);
    listed.sort_by(|a, b| a.0.as_bytes().cmp(b.0.as_bytes()));
    let mut sha = Sha256::new();
    for (relative, path) in listed {
        sha.update(relative.as_bytes());
        sha.update([0]);
        sha.update(std::fs::read(path).unwrap());
        sha.update([0]);
    }
    hex::encode(sha.finalize())[..6].to_owned()
}

fn mismatches(root: &Path) -> Vec<String> {
    let mut wrong = Vec::new();
    for entry in std::fs::read_dir(root).unwrap() {
        let folder = entry.unwrap().path();
        let name = folder.file_name().unwrap().to_string_lossy().into_owned();
        let hash = hash6(&folder);
        if !name.ends_with(&format!("-{hash}")) {
            wrong.push(format!("{name}: its content hashes to {hash}"));
        }
    }
    wrong
}

fn manifest_name(folder: &Path) -> String {
    let manifest: Value =
        serde_json::from_slice(&std::fs::read(folder.join("rup-extension.json")).unwrap()).unwrap();
    manifest["name"].as_str().unwrap().to_owned()
}

struct Fx {
    daemon: rupd_harness::Rupd,
    secret: String,
    _root: tempfile::TempDir,
}

impl Fx {
    async fn start(folder: &Path, ext: &str) -> Self {
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let project = base.join("proj");
        let home = base.join("home");
        let extensions = home.join(".roundup/extensions");
        std::fs::create_dir_all(&project).unwrap();
        std::fs::create_dir_all(base.join("data")).unwrap();
        let target = extensions.join(ext);
        let mut listed = Vec::new();
        files(folder, folder, &mut listed);
        for (relative, path) in listed {
            let to = target.join(relative);
            std::fs::create_dir_all(to.parent().unwrap()).unwrap();
            std::fs::copy(path, to).unwrap();
        }
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let mut daemon = rupd_harness::start(&bin, &project, true, |cmd| {
            cmd.env("HOME", &home)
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
        Self {
            daemon,
            secret,
            _root: root,
        }
    }

    async fn attested(&self) -> Client {
        let client = Client::connect(&self.daemon.socket).await.unwrap();
        client
            .request("app.attest", json!({ "secret": self.secret }))
            .await
            .unwrap();
        client
    }

    async fn panel_after(&self, client: &Client, ext: &str, after: Option<&str>) -> Value {
        let mut tick = tokio::time::interval(Duration::from_millis(25));
        for _ in 0..600 {
            let read = client
                .request("panel.read", json!({ "dir": ext }))
                .await
                .unwrap();
            if read["render"].is_string() && read["render"].as_str() != after {
                return read;
            }
            tick.tick().await;
        }
        panic!("{ext} showed no panel after {after:?}");
    }
}

fn text_of(read: &Value, id: &str) -> String {
    read["panel"]["elements"][id]["text"]
        .as_str()
        .unwrap()
        .to_owned()
}

async fn run_echo(folder: &Path) {
    let name = manifest_name(folder);
    let fx = Fx::start(folder, "echo").await;
    let app = fx.attested().await;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..600 {
        let listed = app
            .request("extension.capabilities", Value::Null)
            .await
            .unwrap();
        if listed[0]["waiting"] == json!(["panel"]) {
            break;
        }
        tick.tick().await;
    }
    app.request(
        "extension.approve",
        json!({"dir": "echo", "name": name, "uses": ["panel"]}),
    )
    .await
    .unwrap();
    let first = fx.panel_after(&app, "echo", None).await;
    assert_eq!(text_of(&first, "count"), "Pressed 0 times");
    app.request(
        "panel.click",
        json!({"render": first["render"], "element": "again", "inputs": {"name": "ada"}}),
    )
    .await
    .unwrap();
    let next = fx.panel_after(&app, "echo", first["render"].as_str()).await;
    assert_eq!(text_of(&next, "count"), "Pressed 1 times");
    assert_eq!(text_of(&next, "echoed"), r#"echo.again {"name":"ada"}"#);
}

async fn run_catalogue(folder: &Path) {
    let name = manifest_name(folder);
    let fx = Fx::start(folder, "catalogue").await;
    let app = fx.attested().await;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..600 {
        let listed = app
            .request("extension.capabilities", Value::Null)
            .await
            .unwrap();
        if listed[0]["waiting"] == json!(["panel"]) {
            break;
        }
        tick.tick().await;
    }
    app.request(
        "extension.approve",
        json!({"dir": "catalogue", "name": name, "uses": ["panel"]}),
    )
    .await
    .unwrap();
    let first = fx.panel_after(&app, "catalogue", None).await;
    let mut kinds: Vec<_> = first["panel"]["elements"]
        .as_object()
        .unwrap()
        .values()
        .map(|element| element["kind"].as_str().unwrap())
        .collect();
    kinds.sort_unstable();
    kinds.dedup();
    for kind in [
        "wait-row",
        "step-track",
        "decision-head",
        "fact-row",
        "value-chip",
        "choice-row",
        "error-excerpt",
        "action-bar",
        "history-fold",
    ] {
        assert!(kinds.contains(&kind), "{kind} is not in the panel");
    }
    app.request(
        "panel.click",
        json!({"render": first["render"], "element": "go", "inputs": {}}),
    )
    .await
    .unwrap();
    let next = fx
        .panel_after(&app, "catalogue", first["render"].as_str())
        .await;
    assert_eq!(
        next["panel"]["elements"]["fact"]["value"],
        r#"catalogue.go {"pr":12}"#
    );
}

#[tokio::test]
async fn epc8068e_catalogue() {
    let folder = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|folder| manifest_name(folder) == "epc8068e_catalogue")
        .expect("the catalogue fixture folder");
    run_catalogue(&folder).await;
}

#[tokio::test]
async fn ep11_echo() {
    let found: Vec<_> = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .collect();
    assert!(!found.is_empty(), "no fixture folder");
    let wrong = mismatches(&fixtures());
    assert!(wrong.is_empty(), "{wrong:?}");
    for folder in found {
        if manifest_name(&folder) == "ep11_echo" {
            run_echo(&folder).await;
        }
    }
}

async fn run_second(folder: &Path) {
    let name = manifest_name(folder);
    let fx = Fx::start(folder, "second").await;
    let app = fx.attested().await;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..600 {
        let listed = app
            .request("extension.capabilities", Value::Null)
            .await
            .unwrap();
        if listed[0]["waiting"] == json!(["panel"]) {
            break;
        }
        tick.tick().await;
    }
    app.request(
        "extension.approve",
        json!({"dir": "second", "name": name, "uses": ["panel"]}),
    )
    .await
    .unwrap();
    let first = fx.panel_after(&app, "second", None).await;
    assert_eq!(first["panel"]["elements"]["who"]["kind"], "input");
    assert_eq!(text_of(&first, "greeting"), "Nobody greeted yet");
    app.request(
        "panel.click",
        json!({"render": first["render"], "element": "greet", "inputs": {"who": "ada"}}),
    )
    .await
    .unwrap();
    let next = fx
        .panel_after(&app, "second", first["render"].as_str())
        .await;
    assert_eq!(text_of(&next, "greeting"), "Hello, ada");
}

#[tokio::test]
async fn ep18_second_fixture() {
    let folder = std::fs::read_dir(fixtures())
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .find(|folder| manifest_name(folder) == "ep18_second_fixture")
        .expect("the second fixture folder");
    run_second(&folder).await;
}

#[test]
fn ep11_a_fixture_whose_name_hash_differs_from_its_content_fails() {
    let root = tempfile::tempdir().unwrap();
    let folder = root.path().join("2026-12-echo-000000");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("rup-extension.json"), "{}").unwrap();
    let wrong = mismatches(root.path());
    assert_eq!(wrong.len(), 1, "{wrong:?}");
    std::fs::rename(
        &folder,
        root.path().join(format!("2026-12-echo-{}", hash6(&folder))),
    )
    .unwrap();
    assert!(mismatches(root.path()).is_empty());
}
