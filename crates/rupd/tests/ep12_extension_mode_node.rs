#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/attested.rs"]
mod attested;

use attested::{Attested, fake_claude, written};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

pub(crate) struct Fx {
    pub(crate) daemon: Attested,
    pub(crate) project: PathBuf,
    extensions: PathBuf,
    base: PathBuf,
    env: Vec<(&'static str, String)>,
    _root: tempfile::TempDir,
}

impl Fx {
    pub(crate) fn groups_record(&self) -> Value {
        let text = std::fs::read_to_string(self.base.join("home/.roundup/extension-groups.json"));
        serde_json::from_str(&text.unwrap_or_else(|_| "{}".into())).unwrap()
    }

    pub(crate) async fn start(folders: &[(&str, &[&str])]) -> Self {
        Self::start_env(folders, &[]).await
    }

    pub(crate) async fn start_env(
        folders: &[(&str, &[&str])],
        env: &[(&'static str, &str)],
    ) -> Self {
        let env: Vec<_> = env.iter().map(|(k, v)| (*k, (*v).to_owned())).collect();
        let root = tempfile::tempdir().unwrap();
        let base = root.path().canonicalize().unwrap();
        let project = base.join("proj");
        let extensions = base.join("home/.roundup/extensions");
        std::fs::create_dir_all(&extensions).unwrap();
        for (folder, uses) in folders {
            write_ext(&extensions, &project, folder, uses);
        }
        let daemon = Attested::start(&base, "proj", |command| stand_ins(command, &base, &env));
        for (folder, _) in folders {
            daemon.capabilities(folder, |_| true).await;
            daemon
                .app()
                .await
                .request("extension.setOn", json!({"dir": folder, "on": true}))
                .await
                .unwrap();
        }
        Self {
            daemon,
            project,
            extensions,
            base,
            env,
            _root: root,
        }
    }
}

fn write_ext(extensions: &Path, project: &Path, folder: &str, uses: &[&str]) {
    let dir = extensions.join(folder);
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({
        "name": folder,
        "module": "index.mjs",
        "permissions": ["agents"],
        "uses": uses,
    });
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    let module = format!(
        r#"import {{ readFileSync, writeFileSync }} from "node:fs";
const at = (file) => new URL(file, import.meta.url);
export function register(on, hello) {{
  writeFileSync(at("hello.json"), JSON.stringify(hello));
  on("action", {{ name: "spawn.{folder}", label: "Spawn" }}, async ($) => {{
    const named = JSON.parse(readFileSync(at("spawn.json"), "utf8"));
    let spawned;
    try {{
      spawned = await $.agents.spawn({{ cwd: {cwd}, prompt: "p", ...named }});
    }} catch (error) {{
      spawned = {{ error: error.code, message: error.message }};
    }}
    writeFileSync(at("spawned.json"), JSON.stringify(spawned));
  }});
  on("action", {{ name: "note.{folder}", label: "Note" }}, async () => {{
    on.health("all well");
    writeFileSync(at("noted"), "yes");
  }});
}}
"#,
        cwd = json!(project)
    );
    std::fs::write(dir.join("spawn.json"), "{}").unwrap();
    std::fs::write(dir.join("index.mjs"), module).unwrap();
}

impl Fx {
    pub(crate) async fn restart(&mut self) {
        self.daemon.kill();
        let base = self.base.clone();
        let env = self.env.clone();
        self.daemon = Attested::start(&base, "proj", |command| stand_ins(command, &base, &env));
        self.daemon.capabilities("hum", |_| true).await;
    }

    pub(crate) async fn hello_granted(&self, folder: &str, granted: &[&str]) -> Value {
        let file = self.extensions.join(folder).join("hello.json");
        written(&file, |hello| same_set(&hello["granted"], granted)).await
    }

    pub(crate) async fn granted(&self, folder: &str, uses: &[&str]) {
        self.hello_granted(folder, uses).await;
    }

    pub(crate) async fn spawn_as(&self, folder: &str, named: &Value) -> Value {
        let dir = self.extensions.join(folder);
        let _ = std::fs::remove_file(dir.join("spawned.json"));
        std::fs::write(dir.join("spawn.json"), named.to_string()).unwrap();
        self.daemon.run(&format!("spawn.{folder}")).await;
        written(&dir.join("spawned.json"), |_| true).await
    }

    pub(crate) fn daemon_base(&self) -> &Path {
        &self.base
    }

    async fn extension_nodes(&self) -> Vec<Value> {
        self.daemon
            .tree()
            .await
            .into_iter()
            .filter(|node| node["kind"] == "extension")
            .collect()
    }
}

#[tokio::test]
async fn ep12_a_panel_extension_appears_once_in_the_rail_as_a_mode_keyed_by_its_folder() {
    let fx = Fx::start(&[("hum", &["panel"])]).await;
    fx.granted("hum", &["panel"]).await;
    let nodes = fx.extension_nodes().await;
    assert_eq!(nodes.len(), 1, "{nodes:?}");
    assert_eq!(nodes[0]["id"], "ext:hum");
    assert_eq!(nodes[0]["name"], "hum");
    assert!(nodes[0]["parent"].is_null());
    assert_eq!(nodes[0]["state"], "running");
    assert_eq!(nodes[0]["panel"], false);
    assert!(nodes[0].get("terminal_id").is_none() && nodes[0].get("status").is_none());
    assert!(
        fx.daemon
            .tree()
            .await
            .iter()
            .all(|node| node["kind"] != "agent")
    );
}

#[tokio::test]
async fn ep12_an_extension_granted_nothing_has_no_node() {
    let fx = Fx::start(&[("hum", &[])]).await;
    fx.hello_granted("hum", &[]).await;
    assert!(fx.extension_nodes().await.is_empty());
}

#[tokio::test]
async fn ep12_a_health_frame_changes_the_nodes_note_and_raises_no_alert() {
    let fx = Fx::start(&[("hum", &["panel"])]).await;
    fx.granted("hum", &["panel"]).await;
    assert!(fx.extension_nodes().await[0].get("health").is_none());
    let mut events = fx.daemon.user().await;
    events.request("events.subscribe", json!({})).await.unwrap();
    fx.daemon.run("note.hum").await;
    let mut tick = tokio::time::interval(Duration::from_millis(25));
    for _ in 0..400 {
        if fx.extension_nodes().await[0]["health"] == "all well" {
            break;
        }
        tick.tick().await;
    }
    assert_eq!(fx.extension_nodes().await[0]["health"], "all well");
    while let Ok(Some(event)) =
        tokio::time::timeout(Duration::from_millis(300), events.next_event()).await
    {
        let event = serde_json::to_value(event).unwrap();
        assert!(
            ["rail.changed", "action.userChanged"].contains(&event["name"].as_str().unwrap()),
            "{event}"
        );
    }
}

#[tokio::test]
async fn ep13_a_spawn_from_an_extension_granted_agents_place_sits_under_its_node() {
    let fx = Fx::start(&[("hum", &["panel", "agents.place"])]).await;
    fx.granted("hum", &["panel", "agents.place"]).await;
    let other = fx
        .daemon
        .user()
        .await
        .request("agent.spawn", json!({"cwd": fx.project, "prompt": "p"}))
        .await
        .unwrap();
    let named = fx.spawn_as("hum", &json!({"parent": other["id"]})).await;
    assert!(named["error"].is_null(), "{named}");
    let tree = fx.daemon.tree().await;
    let placed = tree.iter().find(|n| n["id"] == named["id"]).unwrap();
    assert_eq!(placed["parent"], "ext:hum");
    let ext = tree.iter().position(|n| n["id"] == "ext:hum").unwrap();
    let at = tree.iter().position(|n| n["id"] == named["id"]).unwrap();
    assert!(ext < at);
}

#[tokio::test]
async fn ep13_without_the_grant_the_agent_goes_to_the_project_root() {
    let fx = Fx::start(&[("hum", &["panel"])]).await;
    fx.hello_granted("hum", &["panel"]).await;
    let named = fx.spawn_as("hum", &json!({})).await;
    assert!(named["error"].is_null(), "{named}");
    let tree = fx.daemon.tree().await;
    let placed = tree.iter().find(|n| n["id"] == named["id"]).unwrap();
    assert!(placed["parent"].is_null(), "{placed}");
}

#[tokio::test]
async fn hu4_taken_and_lapsed_stop_the_extensions_agents() {
    let fx = Fx::start(&[("hum", &["agents.place", "todos.own"])]).await;
    fx.granted("hum", &["agents.place", "todos.own"]).await;
    let user = fx.daemon.user().await;
    let todo = user
        .request("todo.create", json!({"title": "t"}))
        .await
        .unwrap()["id"]
        .clone();
    let hum = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    user.request("todo.assign", json!({"id": todo, "owner": hum}))
        .await
        .unwrap();
    let for_todo = fx.spawn_as("hum", &json!({"todo": todo})).await;
    let other = fx.spawn_as("hum", &json!({})).await;
    assert!(for_todo["error"].is_null() && other["error"].is_null());

    let states = || async {
        let tree = fx.daemon.tree().await;
        let of = |id: &Value| {
            let node = tree.iter().find(|n| n["id"] == *id).unwrap();
            node["terminal_id"].is_string()
        };
        json!([of(&for_todo["id"]), of(&other["id"])])
    };
    assert_eq!(states().await, json!([true, true]));

    user.request("todo.assign", json!({"id": todo, "owner": null}))
        .await
        .unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut state = states().await;
    for _ in 0..100 {
        if state[0] == json!(false) {
            break;
        }
        tick.tick().await;
        state = states().await;
    }
    assert_eq!(state, json!([false, true]));
}

fn same_set(held: &Value, wanted: &[&str]) -> bool {
    let mut held: Vec<&str> = held
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .collect();
    let mut wanted = wanted.to_vec();
    held.sort_unstable();
    wanted.sort_unstable();
    held == wanted
}

fn hum_uses() -> Vec<String> {
    let path =
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../extensions/hum/rup-extension.json");
    let manifest: Value = serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap();
    serde_json::from_value(manifest["uses"].clone()).unwrap()
}

#[tokio::test]
async fn hu82_a_step_agent_sits_under_hums_mode() {
    let uses = hum_uses();
    let uses: Vec<&str> = uses.iter().map(String::as_str).collect();
    let fx = Fx::start(&[("hum", &uses)]).await;
    fx.hello_granted("hum", &uses).await;
    let started = fx
        .spawn_as("hum", &json!({"name": "#243 Fix · building"}))
        .await;
    assert!(started["error"].is_null(), "{started}");
    let tree = fx.daemon.tree().await;
    let placed = tree.iter().find(|n| n["id"] == started["id"]).unwrap();
    assert_eq!(placed["parent"], "ext:hum");
}

#[test]
fn hu82_the_manifest_grants_agents_place() {
    assert!(hum_uses().iter().any(|used| used == "agents.place"));
}

#[tokio::test]
async fn ep37_a_placed_agent_is_under_its_node_after_a_restart() {
    let mut fx = Fx::start(&[("hum", &["panel", "agents.place"])]).await;
    fx.granted("hum", &["panel", "agents.place"]).await;
    let named = fx.spawn_as("hum", &json!({})).await;
    assert!(named["error"].is_null(), "{named}");
    fx.restart().await;
    let tree = fx.daemon.tree().await;
    let placed = tree.iter().find(|n| n["id"] == named["id"]).unwrap();
    assert_eq!(placed["parent"], "ext:hum");
}

#[tokio::test]
async fn ep37_a_placement_without_its_grant_goes_to_the_project_root() {
    let mut fx = Fx::start(&[("hum", &["panel", "agents.place"])]).await;
    fx.granted("hum", &["panel", "agents.place"]).await;
    let named = fx.spawn_as("hum", &json!({})).await;
    assert!(named["error"].is_null(), "{named}");
    fx.daemon.kill();
    write_ext(&fx.extensions, &fx.project, "hum", &["panel"]);
    fx.restart().await;
    fx.hello_granted("hum", &["panel"]).await;
    let tree = fx.daemon.tree().await;
    let placed = tree.iter().find(|n| n["id"] == named["id"]).unwrap();
    assert!(placed["parent"].is_null(), "{placed}");
}

fn stand_ins(command: &mut std::process::Command, base: &Path, env: &[(&'static str, String)]) {
    use std::os::unix::fs::PermissionsExt;
    fake_claude(command, base);
    command.envs(env.iter().map(|(k, v)| (*k, v)));
    command.env("FAKE_CLAUDE_ONE_SHOT_LOG", base.join("one-shot"));
    let agy = base.join("agy");
    std::fs::write(&agy, "#!/bin/sh\nexec sleep 600\n").unwrap();
    std::fs::set_permissions(&agy, std::fs::Permissions::from_mode(0o755)).unwrap();
    command
        .env("ROUNDUP_AGY_BIN", agy)
        .env("ROUNDUP_AGY_DIR", std::env::temp_dir());
}
