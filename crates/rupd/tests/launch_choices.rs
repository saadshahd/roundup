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
use std::path::PathBuf;
use std::time::Duration;

struct Run {
    _daemon: rupd_harness::Rupd,
    dir: tempfile::TempDir,
    user: Client,
}

impl Run {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let daemon = rupd_harness::start(&bin, dir.path(), true, |cmd| {
            cmd.env("ROUNDUP_RUP_BIN", bin.with_file_name("rup"))
                .env(
                    "ROUNDUP_CLAUDE_BIN",
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../rup/tests/e2e/fake_claude.py"),
                )
                .env("ROUNDUP_OPENCODE_BIN", dir.path().join("opencode"))
                .env("ROUNDUP_SIDECAR_DIR", dir.path().join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", dir.path().join("config"))
                .env("FAKE_CLAUDE_LAUNCH_LOG", dir.path().join("launches"));
        });
        let user = Client::connect(&daemon.socket).await.unwrap();
        Self {
            _daemon: daemon,
            dir,
            user,
        }
    }

    async fn launches(&self, count: usize) -> Vec<Value> {
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let values: Vec<Value> = std::fs::read_to_string(self.dir.path().join("launches"))
                    .unwrap_or_default()
                    .lines()
                    .map(|s| serde_json::from_str(s).unwrap())
                    .collect();
                if values.len() >= count {
                    return values;
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap()
    }
}

#[tokio::test]
async fn u3802_models_list_returns_the_offered_engines() {
    let run = Run::start().await;
    let listed = run.user.request("models.list", Value::Null).await.unwrap();
    assert_eq!(
        listed["engines"],
        json!([{
            "id":"claude-code", "label":"Claude Code",
            "models": [
                {"id":"fable", "label":"Fable"},
                {"id":"opus", "label":"Opus"},
                {"id":"sonnet", "label":"Sonnet"},
                {"id":"haiku", "label":"Haiku"}
            ],
            "efforts": [
                {"id":"low", "label":"Low"},
                {"id":"medium", "label":"Medium"},
                {"id":"high", "label":"High"},
                {"id":"xhigh", "label":"Extra high"},
                {"id":"max", "label":"Max"}
            ]
        }, {
            "id":"opencode", "label":"OpenCode",
            "models": listed["engines"][1]["models"],
            "efforts": []
        }, {
            "id":"codex", "label":"Codex",
            "models": listed["engines"][2]["models"],
            "efforts": listed["engines"][2]["efforts"]
        }, {
            "id":"agy", "label":"Antigravity",
            "models": listed["engines"][3]["models"],
            "efforts": []
        }])
    );
    run.user
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":listed["engines"][0]["id"]}),
        )
        .await
        .unwrap();
    assert_eq!(run.launches(1).await.len(), 1);
    let error = run
        .user
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"unimplemented"}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::INVALID_PARAMS);
    assert_eq!(
        run.user
            .request("rail.tree", json!({}))
            .await
            .unwrap()
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(run.launches(1).await.len(), 1);
}

impl Run {
    async fn node(&self, id: &Value) -> Value {
        let node = tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                let tree = self.user.request("rail.tree", json!({})).await.unwrap();
                if let Some(node) = tree.as_array().unwrap().iter().find(|n| n["id"] == *id)
                    && node["status"]["kind"] == "idle"
                {
                    return node.clone();
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        })
        .await
        .unwrap();
        rupd_harness::spool_drained(self.dir.path()).await;
        node
    }
}

fn mode(launch: &Value) -> Option<&str> {
    launch["argv"]
        .as_array()
        .unwrap()
        .windows(2)
        .find(|a| a[0] == "--permission-mode")
        .and_then(|a| a[1].as_str())
}

#[tokio::test]
async fn u3801_rpc_launch_choices_reach_spawn_and_resume() {
    let run = Run::start().await;
    let mut count = 0;
    for selected in [
        None,
        Some("default"),
        Some("acceptEdits"),
        Some("plan"),
        Some("auto"),
    ] {
        let mut params = json!({"cwd":run.dir.path()});
        if let Some(selected) = selected {
            params["permissionMode"] = selected.into();
        }
        let child = run.user.request("agent.spawn", params).await.unwrap();
        run.node(&child["id"]).await;
        count += 1;
        assert_eq!(mode(&run.launches(count).await[count - 1]), selected);
        let mut params = json!({"id":child["id"], "mode":"normal"});
        if let Some(selected) = selected {
            params["permissionMode"] = selected.into();
        }
        run.user.request("agent.resume", params).await.unwrap();
        count += 1;
        assert_eq!(mode(&run.launches(count).await[count - 1]), selected);
        run.user
            .request("agent.stop", json!({"id":child["id"]}))
            .await
            .unwrap();
        let door = run
            .user
            .request("rail.createWorkstream", json!({"name":"work"}))
            .await
            .unwrap();
        let mut params = json!({"id":door["id"]});
        if let Some(selected) = selected {
            params["permissionMode"] = selected.into();
        }
        run.user.request("rail.startDoor", params).await.unwrap();
        run.node(&door["id"]).await;
        count += 1;
        assert_eq!(mode(&run.launches(count).await[count - 1]), selected);
        run.user
            .request("agent.stop", json!({"id":door["id"]}))
            .await
            .unwrap();
        let mut start = json!({"id":door["id"]});
        if let Some(selected) = selected {
            start["permissionMode"] = selected.into();
        }
        run.user.request("rail.startDoor", start).await.unwrap();
        count += 1;
        let launches = run.launches(count).await;
        assert_eq!(mode(&launches[count - 1]), selected);
        assert!(
            launches[count - 1]["argv"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a == "--resume")
        );
        run.user
            .request("agent.stop", json!({"id":door["id"]}))
            .await
            .unwrap();
    }
}

#[tokio::test]
async fn u3801_an_agent_cannot_select_launch_permissions() {
    let run = Run::start().await;
    let child = run
        .user
        .request("agent.spawn", json!({"cwd":run.dir.path()}))
        .await
        .unwrap();
    run.node(&child["id"]).await;
    let agent = Client::connect(&run._daemon.socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":child["id"]}}),
        )
        .await
        .unwrap();
    for (method, params) in [
        (
            "agent.spawn",
            json!({"cwd":run.dir.path(), "permissionMode":"acceptEdits"}),
        ),
        (
            "agent.resume",
            json!({"id":child["id"], "permissionMode":"auto"}),
        ),
    ] {
        let error = agent.request(method, params).await.unwrap_err();
        assert_eq!(error.code, rpc::code::FORBIDDEN);
    }
    assert_eq!(run.launches(1).await.len(), 1);
}

#[tokio::test]
async fn u3801_an_agent_restart_keeps_the_users_permission_choice() {
    let run = Run::start().await;
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request("rail.startDoor", json!({"id":door["id"]}))
        .await
        .unwrap();
    run.node(&door["id"]).await;
    let agent = Client::connect(&run._daemon.socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let child = agent.request("agent.spawn", json!({"cwd":run.dir.path(), "order":{"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]},"role":"job"})).await.unwrap();
    run.node(&child["id"]).await;
    run.user
        .request(
            "agent.resume",
            json!({"id":child["id"], "mode":"normal", "permissionMode":"plan"}),
        )
        .await
        .unwrap();
    agent
        .request("agent.extras_add", json!({"id":child["id"], "extras":{}}))
        .await
        .unwrap();
    assert_eq!(mode(&run.launches(4).await[3]), Some("plan"));
}

#[tokio::test]
async fn u3802_an_agent_names_a_listed_engine_for_each_start() {
    let run = Run::start().await;
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request("rail.startDoor", json!({"id":door["id"]}))
        .await
        .unwrap();
    run.node(&door["id"]).await;
    let agent = Client::connect(&run._daemon.socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let child = agent
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"claude-code", "role":"job",
                "order":{"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]}}),
        )
        .await
        .unwrap();
    assert_eq!(run.node(&child["id"]).await["engine"], "claude-code");
    let other = agent
        .request("rail.createWorkstream", json!({"name":"other"}))
        .await
        .unwrap();
    agent
        .request(
            "rail.startDoor",
            json!({"id":other["id"], "engine":"claude-code"}),
        )
        .await
        .unwrap();
    assert_eq!(run.node(&other["id"]).await["engine"], "claude-code");
    let error = agent
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"unimplemented", "role":"job",
                "order":{"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]}}),
        )
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::INVALID_PARAMS);
}

#[tokio::test]
async fn ar1_a_spawn_on_auto_records_its_route_reason() {
    let run = Run::start().await;
    let stub = run.dir.path().join("opencode");
    std::fs::write(&stub, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request("rail.startDoor", json!({"id":door["id"]}))
        .await
        .unwrap();
    run.node(&door["id"]).await;
    let agent = Client::connect(&run._daemon.socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let order = json!({"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]});
    let routed = agent
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"auto", "role":"job", "order":order}),
        )
        .await
        .unwrap();
    let named = agent
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"claude-code", "role":"job", "order":order}),
        )
        .await
        .unwrap();
    let tree = run.user.request("rail.tree", json!({})).await.unwrap();
    let find = |id: &Value| {
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == *id)
            .unwrap()
            .clone()
    };
    let (routed, named) = (find(&routed["id"]), find(&named["id"]));
    assert!(!routed["route_reason"].as_str().unwrap().is_empty());
    assert!(!routed["route_reason"].as_str().unwrap().contains('%'));
    assert!(named["route_reason"].is_null(), "{named}");
}

fn priced(value: &Value, path: &str, found: &mut Vec<String>) {
    const KEYS: [&str; 6] = ["price", "cost", "usd", "dollar", "token", "remaining_pct"];
    match value {
        Value::Object(map) => {
            for (key, inner) in map {
                let lower = key.to_lowercase();
                if KEYS.iter().any(|k| lower.contains(k)) {
                    found.push(format!("{path}.{key}"));
                }
                priced(inner, &format!("{path}.{key}"), found);
            }
        }
        Value::Array(items) => items.iter().for_each(|i| priced(i, path, found)),
        Value::String(text) if text.contains('$') => found.push(format!("{path}={text}")),
        _ => {}
    }
}

#[tokio::test]
async fn ar4_no_rpc_result_carries_a_price_or_token_count() {
    let run = Run::start().await;
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request("rail.startDoor", json!({"id":door["id"]}))
        .await
        .unwrap();
    run.node(&door["id"]).await;
    let agent = Client::connect(&run._daemon.socket).await.unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":door["id"]}}),
        )
        .await
        .unwrap();
    let order = json!({"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]});
    let spawned = agent
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"auto", "role":"job", "order":order}),
        )
        .await
        .unwrap();
    let tree = run.user.request("rail.tree", json!({})).await.unwrap();
    let mut found = Vec::new();
    priced(&spawned, "spawn", &mut found);
    priced(&tree, "tree", &mut found);
    assert!(found.is_empty(), "{found:?}");
}

#[test]
fn ar4_an_idle_daemon_starts_no_headroom_poll() {
    let src = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut stack = vec![src];
    while let Some(dir) = stack.pop() {
        for entry in std::fs::read_dir(dir).unwrap().flatten() {
            let path = entry.path();
            if path.is_dir() {
                stack.push(path);
            } else if path.extension().is_some_and(|e| e == "rs") {
                let text = std::fs::read_to_string(&path).unwrap();
                assert!(
                    !text.contains("quota_headroom") && !text.contains("route_auto"),
                    "{} reads headroom outside a launch",
                    path.display()
                );
            }
        }
    }
}
