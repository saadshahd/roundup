use std::path::Path;
use std::time::Duration;

use serde_json::{Value, json};

use crate::attested::{Attested, fake_claude};

const DECIDES: &str = r#"
export function register(on) {
  on("decide", async () => [{ kind: "yesNo", id: "allow", yes: 0.9, confidence: 0.95 }]);
}
"#;

fn spawn(base: &Path) -> Attested {
    Attested::start(base, "proj", |command| fake_claude(command, base))
}

async fn settings_until(daemon: &Attested, ready: impl Fn(&Value) -> bool) -> Value {
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..400 {
        tick.tick().await;
        let settings = daemon.settings("advisor").await;
        if ready(&settings) {
            return settings;
        }
    }
    panic!(
        "advisor never got there: {}",
        daemon.settings("advisor").await
    );
}

#[tokio::test]
async fn unk2_an_extensions_last_answer_survives_a_restart() {
    let root = tempfile::tempdir().unwrap();
    let base = root.path().canonicalize().unwrap();
    let dir = base.join("home/.roundup/extensions/advisor");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name": "advisor", "module": "index.mjs", "permissions": [],
        "uses": ["decide"], "settings": [{"name": "permissionAdvice",
            "label": "Permission advice", "type": "bool", "default": false}]});
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), DECIDES).unwrap();

    let mut daemon = spawn(&base);
    daemon
        .approve("advisor", "advisor", &["decide"])
        .await
        .unwrap();
    daemon.set_on("advisor", true).await;
    let app = daemon.app().await;
    app.request(
        "extension.setSetting",
        json!({"dir": "advisor", "name": "permissionAdvice", "value": true}),
    )
    .await
    .unwrap();
    let parent = app
        .request("rail.createWorkstream", json!({"name": "work"}))
        .await
        .unwrap();
    let agent = app
        .request(
            "agent.spawn",
            json!({"name": "asker", "parent": parent["id"], "cwd": base.join("proj")}),
        )
        .await
        .unwrap();
    let attempt = daemon
        .tree()
        .await
        .into_iter()
        .find(|node| node["id"] == agent["id"])
        .unwrap()["attempt"]
        .clone();
    let prompt = json!({"id": agent["id"], "attempt": attempt, "payload": {
        "hook_event_name": "PermissionRequest", "tool_name": "Bash",
        "tool_input": {"command": "ls"}}});
    let client = daemon.user().await;
    let asked = tokio::spawn(async move {
        let _ = client.request("agent.signal", prompt).await;
    });
    let before = settings_until(&daemon, |settings| {
        settings["last_answer"]["state"] == "answered"
    })
    .await;
    asked.abort();

    daemon.kill();
    let daemon = spawn(&base);
    let after = settings_until(&daemon, |settings| !settings["last_answer"].is_null()).await;
    assert_eq!(after["last_answer"], before["last_answer"]);
}
