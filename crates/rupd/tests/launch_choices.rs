use crate::rupd_harness;
use rpc::Client;
use rupd::test_support::{until, until_async};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::time::Duration;

mod r8883f_first_order;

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
                .env("ROUNDUP_CODEX_BIN", dir.path().join("codex"))
                .env("ROUNDUP_AGY_BIN", dir.path().join("agy"))
                .env("ROUNDUP_AGY_DIR", std::env::temp_dir())
                .env("ROUNDUP_SIDECAR_DIR", dir.path().join("unused-sidecar"))
                .env("CLAUDE_CONFIG_DIR", dir.path().join("config"))
                .env("FAKE_CLAUDE_LAUNCH_LOG", dir.path().join("launches"))
                .env("FAKE_CLAUDE_USAGE_LOG", dir.path().join("usage-reads"));
        });
        let user = Client::connect(&daemon.socket).await.unwrap();
        Self {
            _daemon: daemon,
            dir,
            user,
        }
    }

    async fn launches(&self, count: usize) -> Vec<Value> {
        until(Duration::from_secs(5), &format!("{count} launches"), || {
            let values: Vec<Value> = std::fs::read_to_string(self.dir.path().join("launches"))
                .unwrap_or_default()
                .lines()
                .map(|s| serde_json::from_str(s).unwrap())
                .collect();
            (values.len() >= count).then_some(values)
        })
        .await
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
        }, {
            "id":"auto", "label":"Automatic", "models": [], "efforts": []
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
        let node = until_async(Duration::from_secs(5), "idle node", async || {
            let tree = self.user.request("rail.tree", json!({})).await.unwrap();
            tree.as_array()
                .unwrap()
                .iter()
                .find(|n| n["id"] == *id && n["status"]["kind"] == "idle")
                .cloned()
        })
        .await;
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
        .request(
            "rail.startDoor",
            json!({"id":door["id"], "engine":"claude-code"}),
        )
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

async fn node_of(run: &Run, id: &Value) -> Value {
    let tree = run.user.request("rail.tree", json!({})).await.unwrap();
    tree.as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == *id)
        .unwrap()
        .clone()
}

async fn stub_opencode(run: &Run) {
    let stub = run.dir.path().join("opencode");
    std::fs::write(&stub, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

#[tokio::test]
async fn ar1_a_model_named_without_an_engine_routes_to_an_engine_that_lists_it() {
    let run = Run::start().await;
    stub_opencode(&run).await;
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request(
            "rail.startDoor",
            json!({"id":door["id"], "model":"sonnet", "effort":"high"}),
        )
        .await
        .unwrap();
    let node = node_of(&run, &door["id"]).await;
    assert_eq!(
        (&node["engine"], &node["model"], &node["effort"]),
        (&json!("claude-code"), &json!("sonnet"), &json!("high")),
        "{node}"
    );
}

#[tokio::test]
async fn ar1_a_door_role_saved_on_auto_routes_a_start_naming_no_engine() {
    let run = Run::start().await;
    stub_opencode(&run).await;
    run.user
        .request(
            "project.setModels",
            json!({"roles":[{"role":"door","engine":"auto","model":null,"effort":null}]}),
        )
        .await
        .unwrap();
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request("rail.startDoor", json!({"id":door["id"]}))
        .await
        .unwrap();
    let node = node_of(&run, &door["id"]).await;
    assert!(!node["route_reason"].as_str().unwrap().is_empty(), "{node}");
}

#[tokio::test]
async fn ar1_a_spawn_by_the_user_naming_no_engine_routes() {
    let run = Run::start().await;
    stub_opencode(&run).await;
    let spawned = run
        .user
        .request("agent.spawn", json!({"cwd":run.dir.path()}))
        .await
        .unwrap();
    let node = node_of(&run, &spawned["id"]).await;
    assert!(!node["route_reason"].as_str().unwrap().is_empty(), "{node}");
}

struct Auto {
    run: Run,
    door: Client,
}

impl Auto {
    async fn start() -> Self {
        let run = Run::start().await;
        for name in ["opencode", "codex", "agy"] {
            let stub = run.dir.path().join(name);
            let log = run.dir.path().join("stub-argv");
            std::fs::write(
                &stub,
                format!(
                    "#!/bin/sh\necho \"{} $*\" >> {}\nexec sleep 30\n",
                    name,
                    log.display()
                ),
            )
            .unwrap();
            std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
        }
        let ws = run
            .user
            .request("rail.createWorkstream", json!({"name":"work"}))
            .await
            .unwrap();
        run.user
            .request(
                "rail.startDoor",
                json!({"id":ws["id"], "engine":"claude-code"}),
            )
            .await
            .unwrap();
        run.node(&ws["id"]).await;
        let door = Client::connect(&run._daemon.socket).await.unwrap();
        door.request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":ws["id"]}}),
        )
        .await
        .unwrap();
        Self { run, door }
    }

    async fn spawn(&self, engine: &str) -> Value {
        self.spawn_with(json!({"engine":engine})).await
    }

    async fn spawn_with(&self, choice: Value) -> Value {
        let order = json!({"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]});
        let spawned = self
            .door
            .request(
                "agent.spawn",
                json!({"cwd":self.run.dir.path(), "engine":choice["engine"], "model":choice["model"], "effort":choice["effort"], "worktree":choice["worktree"], "role":"job", "order":order}),
            )
            .await
            .unwrap();
        self.tree()
            .await
            .into_iter()
            .find(|n| n["id"] == spawned["id"])
            .unwrap()
    }

    async fn tree(&self) -> Vec<Value> {
        let tree = self.run.user.request("rail.tree", json!({})).await.unwrap();
        tree.as_array().unwrap().clone()
    }

    async fn exhaust(&self, node: &Value, resets_at: i64) {
        self.run
            .user
            .request(
                "agent.signal",
                json!({"id":node["id"],"attempt":node["attempt"],"payload":{
                    "hook_event_name":"UserPromptSubmit"}}),
            )
            .await
            .unwrap();
        self.run
            .user
            .request(
                "agent.signal",
                json!({"id":node["id"],"attempt":node["attempt"],"payload":{
                    "hook_event_name":"StopFailure","error":"rate_limit","resets_at":resets_at}}),
            )
            .await
            .unwrap();
    }

    async fn exhaust_agy(&self, node: &Value) {
        let recorded: Value = serde_json::from_str(include_str!(
            "../../agents/src/agy/recorded/later_calls.json"
        ))
        .unwrap();
        let stop = recorded
            .as_object()
            .unwrap()
            .values()
            .flat_map(|calls| calls.as_array().unwrap())
            .find(|payload| payload["terminationReason"] == "ERROR")
            .cloned()
            .expect("a recorded quota stop");
        self.run
            .user
            .request(
                "agent.signal",
                json!({"id":node["id"],"attempt":node["attempt"],"payload":stop}),
            )
            .await
            .unwrap();
    }

    async fn replacement(&self, old: &Value) -> Value {
        let mut watcher = Client::connect(&self.run._daemon.socket).await.unwrap();
        watcher
            .request("events.subscribe", Value::Null)
            .await
            .unwrap();
        tokio::time::timeout(Duration::from_secs(20), async {
            loop {
                let tree = self.tree().await;
                let gone = tree.iter().all(|n| n["id"] != old["id"]);
                let fresh = tree.iter().find(|n| {
                    n["id"] != old["id"] && n["route_reason"].is_string() && n["engine"].is_string()
                });
                if let (true, Some(fresh)) = (gone, fresh) {
                    return fresh.clone();
                }
                watcher.next_event().await.expect("the Daemon stays up");
            }
        })
        .await
        .expect("the exhausted Agent is replaced")
    }
}

const RESETS_AT: i64 = 4_102_444_800_000;

fn pair(node: &Value) -> (Value, Value) {
    (node["engine"].clone(), node["model"].clone())
}

#[tokio::test]
async fn ar3_quota_exhausted_marks_the_pair_until_resets_at() {
    let auto = Auto::start().await;
    let init =
        "git init -q -b main && git -c user.name=t -c user.email=t@t commit -q --allow-empty -m x";
    let ran = std::process::Command::new("sh")
        .args(["-c", init])
        .current_dir(auto.run.dir.path())
        .status();
    assert!(ran.unwrap().success());
    let first = auto
        .spawn_with(json!({"engine":"auto","worktree":{"branch":"keep"}}))
        .await;
    assert!(first["worktree"].is_object(), "{first}");
    auto.exhaust(&first, RESETS_AT).await;
    let second = auto.replacement(&first).await;
    assert_ne!(pair(&second), pair(&first));
    assert_eq!(second["worktree"], first["worktree"]);
    let third = auto.spawn("auto").await;
    assert_ne!(pair(&third), pair(&first));
}

#[tokio::test]
async fn ar3_the_next_candidate_resumes_from_the_pad_note_with_a_new_route_reason() {
    let auto = Auto::start().await;
    let first = auto.spawn("auto").await;
    auto.exhaust(&first, RESETS_AT).await;
    let second = auto.replacement(&first).await;
    assert_ne!(second["route_reason"], first["route_reason"]);
    let note = auto
        .run
        .user
        .request(
            "pad.read",
            json!({"name": format!("note-{}", first["id"].as_str().unwrap())}),
        )
        .await
        .unwrap();
    assert!(note["text"].as_str().unwrap().contains("Next step"));
    assert_eq!(second["parent"], first["parent"]);
}

#[tokio::test]
async fn ar3_an_explicit_agent_is_not_rerouted() {
    let auto = Auto::start().await;
    let named = auto.spawn("claude-code").await;
    auto.exhaust(&named, RESETS_AT).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tree = auto.tree().await;
    let still = tree.iter().find(|n| n["id"] == named["id"]).unwrap();
    assert!(still["route_reason"].is_null());
    assert_eq!(
        tree.iter().filter(|n| n["kind"] == "agent").count(),
        1,
        "{tree:?}"
    );
}

#[tokio::test]
async fn ar14_an_antigravity_quota_stop_marks_the_pair_and_reroutes_an_auto_agent() {
    let auto = Auto::start().await;
    let first = auto.spawn("auto").await;
    auto.exhaust_agy(&first).await;
    let second = auto.replacement(&first).await;
    assert_ne!(pair(&second), pair(&first));
    let third = auto.spawn("auto").await;
    assert_ne!(pair(&third), pair(&first));
}

#[tokio::test]
async fn ar14_an_explicit_antigravity_agent_is_not_rerouted() {
    let auto = Auto::start().await;
    let named = auto.spawn("agy").await;
    auto.exhaust_agy(&named).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tree = auto.tree().await;
    let still = tree.iter().find(|n| n["id"] == named["id"]).unwrap();
    assert!(still["route_reason"].is_null());
    assert_eq!(
        tree.iter().filter(|n| n["kind"] == "agent").count(),
        1,
        "{tree:?}"
    );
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
    let stub = run.dir.path().join("opencode");
    std::fs::write(&stub, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"work"}))
        .await
        .unwrap();
    run.user
        .request(
            "rail.startDoor",
            json!({"id":door["id"], "engine":"claude-code"}),
        )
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

#[tokio::test]
async fn ar4_an_idle_daemon_starts_no_headroom_poll() {
    let run = Run::start().await;
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert!(
        !run.dir.path().join("launches").exists(),
        "an idle daemon launched a vendor process"
    );
}

#[tokio::test]
async fn ar8_an_idle_daemon_starts_no_read_after_its_start_read() {
    let run = Run::start().await;
    let reads = || {
        std::fs::read_to_string(run.dir.path().join("usage-reads"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    let (seen, events) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = seen.send(event);
    })
    .unwrap();
    notify::Watcher::watch(
        &mut watcher,
        run.dir.path(),
        notify::RecursiveMode::NonRecursive,
    )
    .unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while reads() == 0 {
        let left = end.saturating_duration_since(std::time::Instant::now());
        events.recv_timeout(left).expect("the start read").unwrap();
    }
    let after_start = reads();
    tokio::time::sleep(Duration::from_millis(1500)).await;
    assert_eq!(reads(), after_start);
}

#[tokio::test]
async fn ar8_a_limit_error_reads_the_limits_again() {
    let auto = Auto::start().await;
    let reads = || {
        std::fs::read_to_string(auto.run.dir.path().join("usage-reads"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    let (seen, events) = std::sync::mpsc::channel();
    let mut watcher = notify::recommended_watcher(move |event| {
        let _ = seen.send(event);
    })
    .unwrap();
    notify::Watcher::watch(
        &mut watcher,
        auto.run.dir.path(),
        notify::RecursiveMode::NonRecursive,
    )
    .unwrap();
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while reads() == 0 {
        let left = end.saturating_duration_since(std::time::Instant::now());
        events.recv_timeout(left).expect("the start read").unwrap();
    }
    let node = auto.spawn("auto").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let before = reads();
    auto.exhaust(&node, RESETS_AT).await;
    let end = std::time::Instant::now() + Duration::from_secs(5);
    while reads() == before {
        let left = end.saturating_duration_since(std::time::Instant::now());
        events
            .recv_timeout(left)
            .expect("the read after the error")
            .unwrap();
    }
}

#[tokio::test]
async fn ar8_a_missing_command_reads_as_no_reading_and_starts_still_work() {
    let run = Run::start().await;
    let listed = run.user.request("models.list", Value::Null).await.unwrap();
    assert!(listed["engines"].as_array().is_some_and(|e| !e.is_empty()));
}

#[tokio::test]
async fn r8883e_a_workstream_start_answers_once_its_program_took_the_prompt() {
    use std::os::unix::fs::PermissionsExt;
    let run = Run::start().await;
    let codex = run.dir.path().join("codex");
    std::fs::write(&codex, "#!/bin/sh\nsleep 30\n").unwrap();
    std::fs::set_permissions(&codex, std::fs::Permissions::from_mode(0o755)).unwrap();
    let id = run
        .user
        .request(
            "rail.createWorkstream",
            json!({"name":"team","parent":null}),
        )
        .await
        .unwrap()["id"]
        .clone();
    let start = run.user.request(
        "rail.startDoor",
        json!({"id":id,"engine":"codex","prompt":"port the parser"}),
    );
    tokio::pin!(start);
    let running = until_async(Duration::from_secs(15), "a running Codex", async || {
        let tree = run.user.request("rail.tree", json!({})).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id && n["terminal_id"].is_string())
            .cloned()
    });
    let node = tokio::select! {
        answer = &mut start => panic!("answered before the program took it: {answer:?}"),
        node = running => node,
    };
    tokio::time::timeout(Duration::from_secs(1), &mut start)
        .await
        .expect_err("answered before the program took it");
    let taken: Value = serde_json::from_str(include_str!(
        "../../agents/src/codex/recorded/user_prompt_submit.json"
    ))
    .unwrap();
    run.user
        .request(
            "agent.signal",
            json!({"id":id,"attempt":node["attempt"],"payload":agents::cut_payload(&taken)}),
        )
        .await
        .unwrap();
    start.await.unwrap();
}

#[tokio::test]
async fn ar15_an_explicit_agent_that_hits_quota_marks_its_pair_and_is_not_rerouted() {
    let auto = Auto::start().await;
    let named = auto.spawn("claude-code").await;
    auto.exhaust(&named, RESETS_AT).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tree = auto.tree().await;
    assert_eq!(
        tree.iter().filter(|n| n["kind"] == "agent").count(),
        1,
        "{tree:?}"
    );
    let next = auto.spawn("auto").await;
    assert_ne!(pair(&next), pair(&named));
}

#[tokio::test]
async fn ar15_a_door_that_hits_quota_marks_its_engine_and_starts_nothing() {
    let auto = Auto::start().await;
    let door = auto
        .tree()
        .await
        .into_iter()
        .find(|n| n["kind"] != "agent" && n["engine"] == "claude-code")
        .expect("the Door");
    assert!(door["model"].is_null(), "{door}");
    auto.exhaust(&door, RESETS_AT).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tree = auto.tree().await;
    assert_eq!(
        tree.iter().filter(|n| n["kind"] == "agent").count(),
        0,
        "{tree:?}"
    );
    let next = auto.spawn("auto").await;
    assert_ne!(pair(&next), (json!("claude-code"), json!("fable")));
    let ws = auto
        .run
        .user
        .request("rail.createWorkstream", json!({"name":"auto-door"}))
        .await
        .unwrap();
    let start = json!({"id":ws["id"], "engine":"auto"});
    auto.run
        .user
        .request("rail.startDoor", start)
        .await
        .unwrap();
    let on_auto = auto.run.node(&ws["id"]).await;
    assert!(on_auto["route_reason"].is_string(), "{on_auto}");
    auto.exhaust(&on_auto, RESETS_AT).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    let tree = auto.tree().await;
    let still = tree.iter().find(|n| n["id"] == ws["id"]).unwrap();
    assert!(still["terminal_id"].is_string(), "{still}");
}

#[tokio::test]
async fn ar15_a_marked_pair_is_skipped_by_the_next_automatic_start() {
    let auto = Auto::start().await;
    let named = auto.spawn("claude-code").await;
    auto.exhaust(&named, RESETS_AT).await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    for _ in 0..3 {
        let next = auto.spawn("auto").await;
        assert_ne!(pair(&next), pair(&named));
    }
}

#[tokio::test]
async fn pu12_a_pickup_on_another_engine_carries_no_model_or_effort() {
    let auto = Auto::start().await;
    for model in ["opus", "sonnet", "haiku"] {
        let other = auto
            .spawn_with(json!({"engine":"claude-code","model":model}))
            .await;
        auto.exhaust(&other, RESETS_AT).await;
    }
    let first = auto
        .spawn_with(json!({"engine":"auto","effort":"high"}))
        .await;
    assert_eq!(first["effort"], "high", "{first}");
    auto.exhaust(&first, RESETS_AT).await;
    let to = auto.replacement(&first).await;
    assert_ne!(to["engine"], first["engine"], "{to}");
    let model = first["model"].as_str().unwrap();
    let engine = to["engine"].as_str().unwrap();
    let argv = std::fs::read_to_string(auto.run.dir.path().join("stub-argv")).unwrap();
    let launch = argv
        .lines()
        .rev()
        .find(|l| l.starts_with(engine.split('-').next().unwrap()) || l.starts_with("agy"))
        .expect("the other Engine launched");
    assert!(!launch.contains(model), "{launch}");
    assert!(launch.contains(to["model"].as_str().unwrap()), "{launch}");
    assert_ne!(to["model"], first["model"]);
    assert_ne!(to["effort"], first["effort"]);
    assert!(!launch.contains("effort=high"), "{launch}");
}
