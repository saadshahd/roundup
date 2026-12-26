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
    daemon: Option<rupd_harness::Rupd>,
    dir: tempfile::TempDir,
    data: tempfile::TempDir,
    user: Client,
}

fn boot(dir: &std::path::Path, data: &std::path::Path) -> (rupd_harness::Rupd, Client) {
    let claude = Some(dir.join("claude-stub")).filter(|stub| stub.exists());

    let bin = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let daemon = rupd_harness::start(&bin, dir, true, |cmd| {
        cmd.env("ROUNDUP_DATA_DIR", data)
            .env("ROUNDUP_RUP_BIN", bin.with_file_name("rup"))
            .env(
                "ROUNDUP_CLAUDE_BIN",
                claude.unwrap_or_else(|| {
                    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                        .join("../rup/tests/e2e/fake_claude.py")
                }),
            )
            .env("ROUNDUP_OPENCODE_BIN", dir.join("opencode"))
            .env("ROUNDUP_CODEX_BIN", dir.join("codex"))
            .env("ROUNDUP_AGY_BIN", dir.join("agy"))
            .env("ROUNDUP_AGY_DIR", std::env::temp_dir())
            .env("ROUNDUP_SIDECAR_DIR", dir.join("unused-sidecar"))
            .env("CLAUDE_CONFIG_DIR", dir.join("config"))
            .env("FAKE_CLAUDE_LAUNCH_LOG", dir.join("launches"))
            .env("FAKE_CLAUDE_USAGE_LOG", dir.join("usage-reads"));
    });
    let socket = daemon.socket.clone();
    let user = tokio::runtime::Handle::current().block_on_connect(&socket);
    (daemon, user)
}

trait Connect {
    fn block_on_connect(&self, socket: &std::path::Path) -> Client;
}

impl Connect for tokio::runtime::Handle {
    #[expect(
        clippy::disallowed_methods,
        reason = "a plain thread bridges to the runtime until the owner move lands (OC11668d)"
    )]
    fn block_on_connect(&self, socket: &std::path::Path) -> Client {
        tokio::task::block_in_place(|| self.block_on(Client::connect(socket))).unwrap()
    }
}

impl Run {
    async fn start() -> Self {
        Self::start_with(None).await
    }

    async fn start_with(claude: Option<&str>) -> Self {
        let dir = tempfile::tempdir().unwrap();
        if let Some(body) = claude {
            let stub = dir.path().join("claude-stub");
            std::fs::write(&stub, format!("#!/bin/sh\n{body}\n")).unwrap();
            std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755))
                .unwrap();
        }
        let data = tempfile::tempdir().unwrap();
        let path = data.path().canonicalize().unwrap();
        let (daemon, user) = boot(dir.path(), &path);
        Self {
            daemon: Some(daemon),
            dir,
            data,
            user,
        }
    }

    async fn restart(&mut self) {
        let path = self.data.path().canonicalize().unwrap();
        self.daemon = None;
        let (daemon, user) = boot(self.dir.path(), &path);
        self.daemon = Some(daemon);
        self.user = user;
    }

    async fn status(&self) -> Value {
        self.user
            .request("engines.status", Value::Null)
            .await
            .unwrap()
    }

    async fn set_on(&self, engine: &str, on: bool) {
        self.user
            .request("engines.setOn", json!({"engine": engine, "on": on}))
            .await
            .unwrap();
    }

    async fn node(&self, id: &Value) -> Value {
        let mut ticks = tokio::time::interval(Duration::from_millis(10));
        tokio::time::timeout(Duration::from_secs(5), async {
            loop {
                ticks.tick().await;
                let tree = self.user.request("rail.tree", json!({})).await.unwrap();
                if let Some(node) = tree.as_array().unwrap().iter().find(|n| n["id"] == *id) {
                    return node.clone();
                }
            }
        })
        .await
        .unwrap()
    }

    async fn start_door(&self, params: Value) -> Result<Value, rpc::RpcError> {
        let door = self
            .user
            .request("rail.createWorkstream", json!({"name":"work"}))
            .await
            .unwrap();
        let mut params = params;
        params["id"] = door["id"].clone();
        self.user.request("rail.startDoor", params).await?;
        Ok(self.node(&door["id"]).await)
    }
}

fn stub_opencode(run: &Run) {
    let stub = run.dir.path().join("opencode");
    std::fs::write(&stub, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&stub, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
}

fn row<'a>(status: &'a Value, engine: &str) -> &'a Value {
    status["engines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|row| row["engine"] == engine)
        .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246e_every_installed_engine_starts_on() {
    let run = Run::start().await;
    stub_opencode(&run);
    let status = run.status().await;
    for engine in ["claude-code", "opencode"] {
        let own = row(&status, engine);
        assert_eq!(own["installed"], true, "{own}");
        assert_eq!(own["on"], true, "{own}");
    }
    assert_eq!(row(&status, "codex")["installed"], false);
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246e_the_set_survives_a_restart() {
    let mut run = Run::start().await;
    run.set_on("claude-code", false).await;
    assert_eq!(row(&run.status().await, "claude-code")["on"], false);
    run.restart().await;
    let status = run.status().await;
    assert_eq!(row(&status, "claude-code")["on"], false);
    assert_eq!(row(&status, "opencode")["on"], true);
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246e_automatic_never_picks_an_engine_that_is_off() {
    let run = Run::start().await;
    stub_opencode(&run);
    run.set_on("claude-code", false).await;
    let status = run.status().await;
    assert_eq!(status["pick"]["engine"], "opencode", "{status}");
    let door = run.start_door(json!({})).await.unwrap();
    assert_eq!(door["engine"], "opencode", "{door}");
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246e_a_spawn_naming_an_engine_that_is_off_is_refused_with_the_line() {
    let run = Run::start().await;
    run.set_on("claude-code", false).await;
    let error = run
        .start_door(json!({"engine":"claude-code"}))
        .await
        .unwrap_err();
    assert_eq!(
        error.message,
        "Claude Code is turned off in Settings › Engines."
    );
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name":"other"}))
        .await
        .unwrap();
    run.user
        .request("rail.startDoor", json!({"id":door["id"], "engine":"auto"}))
        .await
        .ok();
    let order = json!({"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]});
    let spawn = run
        .user
        .request(
            "agent.spawn",
            json!({"cwd":run.dir.path(), "engine":"claude-code", "role":"job", "order":order}),
        )
        .await
        .unwrap_err();
    assert_eq!(
        spawn.message,
        "Claude Code is turned off in Settings › Engines."
    );
    let tree = run.user.request("rail.tree", json!({})).await.unwrap();
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .all(|node| node["kind"] != "agent"),
        "{tree}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246e_a_start_through_rup_naming_an_engine_that_is_off_is_refused() {
    let run = Run::start().await;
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
    run.set_on("claude-code", false).await;
    let rup = PathBuf::from(env!("CARGO_BIN_EXE_rupd")).with_file_name("rup");
    let order = r#"{"kind":"work","title":"Read repository","ask":"Read repository","done":"Report findings","limits":["Read only"]}"#;
    let out = tokio::process::Command::new(rup)
        .args(["agent", "spawn"])
        .arg(run.dir.path())
        .args(["--agent", &door["id"].to_string()])
        .args(["--role", "job", "--engine", "claude-code", "--order", order])
        .env("RUPD_SOCKET", run.dir.path().join("rupd.sock"))
        .output()
        .await
        .unwrap();
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Claude Code is turned off in Settings › Engines."),
        "{stderr}"
    );
    let tree = run.user.request("rail.tree", json!({})).await.unwrap();
    assert!(
        tree.as_array()
            .unwrap()
            .iter()
            .all(|node| node["kind"] != "agent"),
        "{tree}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246b_engines_status_pick_equals_the_automatic_launch_choice() {
    let run = Run::start().await;
    stub_opencode(&run);
    let status = run.status().await;
    let pick = status["pick"]["engine"].as_str().unwrap().to_owned();
    assert!(!status["pick"]["why"]["kind"].as_str().unwrap().is_empty());
    let door = run.start_door(json!({})).await.unwrap();
    assert_eq!(door["engine"], pick.as_str(), "{door}");
    run.set_on(&pick, false).await;
    let other = run.status().await;
    assert_ne!(other["pick"]["engine"], pick.as_str(), "{other}");
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246f_sessions_count_the_last_seven_days_per_engine() {
    let run = Run::start().await;
    let before = run.status().await;
    let count = |status: &Value| {
        status["sessions"]
            .as_array()
            .unwrap()
            .iter()
            .find(|own| own["engine"] == "claude-code")
            .unwrap()["count"]
            .as_u64()
            .unwrap()
    };
    assert_eq!(count(&before), 0);
    run.start_door(json!({})).await.unwrap();
    assert_eq!(count(&run.status().await), 1);
}

fn sessions_of(status: &Value, engine: &str) -> Value {
    status["sessions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|own| own["engine"] == engine)
        .unwrap()["count"]
        .clone()
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246f_a_start_six_days_old_counts_after_a_restart_and_eight_days_does_not() {
    const DAY_MS: i64 = 86_400_000;
    let mut run = Run::start().await;
    run.start_door(json!({})).await.unwrap();
    let db = rusqlite::Connection::open(run.data.path().join("preferences.db")).unwrap();
    let age = |days: i64| {
        db.execute("UPDATE engine_starts SET at = at - ?1", [days * DAY_MS])
            .unwrap();
    };
    age(6);
    run.restart().await;
    assert_eq!(sessions_of(&run.status().await, "claude-code"), 1);
    run.start_door(json!({})).await.unwrap();
    assert_eq!(sessions_of(&run.status().await, "claude-code"), 2);
    age(2);
    assert_eq!(sessions_of(&run.status().await, "claude-code"), 1);
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246f_counting_since_is_stored_once() {
    let mut run = Run::start().await;
    let first = run.status().await["counting_since"].as_i64().unwrap();
    assert!(first > 1_700_000_000_000, "{first}");
    run.restart().await;
    assert_eq!(
        run.status().await["counting_since"].as_i64().unwrap(),
        first
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246f_an_unreadable_count_leaves_the_rest_of_the_status() {
    let run = Run::start().await;
    let db = rusqlite::Connection::open(run.data.path().join("preferences.db")).unwrap();
    db.execute_batch("DROP TABLE engine_starts").unwrap();
    let status = run.status().await;
    assert_eq!(sessions_of(&status, "claude-code"), Value::Null);
    assert!(
        !status["engines"].as_array().unwrap().is_empty(),
        "{status}"
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246f_two_status_calls_within_five_minutes_read_limits_once() {
    let run = Run::start().await;
    let reads = || {
        std::fs::read_to_string(run.dir.path().join("usage-reads"))
            .unwrap_or_default()
            .lines()
            .count()
    };
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            ticks.tick().await;
            let status = run.status().await;
            if row(&status, "claude-code")["limits"]
                .as_array()
                .unwrap()
                .iter()
                .any(|limit| limit["known"] == true)
            {
                break;
            }
        }
    })
    .await
    .unwrap();
    let settled = reads();
    for _ in 0..3 {
        run.status().await;
    }
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(reads(), settled);
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246g_a_start_naming_no_engine_routes_automatic_and_ignores_a_saved_role() {
    let run = Run::start().await;
    run.user
        .request(
            "project.setModels",
            json!({"roles":[{"role":"door","engine":"claude-code","model":"opus","effort":null}]}),
        )
        .await
        .unwrap();
    let door = run.start_door(json!({})).await.unwrap();
    assert!(
        !door["route_reason"].as_str().unwrap_or_default().is_empty(),
        "{door}"
    );
    assert_ne!(door["model"], "opus", "{door}");
}

fn engines_in(status: &Value) -> Vec<String> {
    status["engines"]
        .as_array()
        .unwrap()
        .iter()
        .map(|row| row["engine"].as_str().unwrap().to_owned())
        .collect()
}

impl Run {
    async fn set_order(&self, order: &[&str]) {
        self.user
            .request("engines.setOrder", json!({"order": order}))
            .await
            .unwrap();
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246h_the_default_order_puts_claude_code_first_and_opencode_last() {
    let run = Run::start().await;
    assert_eq!(
        engines_in(&run.status().await),
        ["claude-code", "codex", "agy", "opencode"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246h_the_order_survives_a_restart_and_covers_every_project() {
    let mut run = Run::start().await;
    run.set_order(&["agy", "codex", "claude-code"]).await;
    run.restart().await;
    assert_eq!(
        engines_in(&run.status().await),
        ["agy", "codex", "claude-code", "opencode"]
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246h_set_order_keeps_opencode_last() {
    let run = Run::start().await;
    run.set_order(&["opencode", "codex", "claude-code"]).await;
    assert_eq!(
        engines_in(&run.status().await),
        ["codex", "claude-code", "agy", "opencode"]
    );
    let refused = run
        .user
        .request("engines.setOrder", json!({"order": ["auto", "codex"]}))
        .await;
    assert!(refused.is_err());
}

#[tokio::test(flavor = "multi_thread")]
async fn u11246h_a_start_naming_no_engine_follows_the_kept_order() {
    let run = Run::start().await;
    stub_opencode(&run);
    let codex = run.dir.path().join("codex");
    std::fs::write(&codex, "#!/bin/sh\nexec sleep 30\n").unwrap();
    std::fs::set_permissions(&codex, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
    assert_eq!(run.status().await["pick"]["engine"], "claude-code");
    run.set_order(&["codex", "claude-code"]).await;
    let status = run.status().await;
    assert_eq!(status["pick"]["engine"], "codex", "{status}");
    run.set_on("codex", false).await;
    assert_eq!(run.status().await["pick"]["engine"], "claude-code");
}

#[tokio::test(flavor = "multi_thread")]
async fn egp5_limits_are_listed_by_name_before_the_first_read() {
    let run = Run::start().await;
    let status = run.status().await;
    let limits = row(&status, "claude-code")["limits"].as_array().unwrap();
    let first = &limits[0];
    if first["known"] == false {
        assert_eq!(first["label"], "This week");
        assert_eq!(first["remaining_pct"], 0);
        assert_eq!(first["resets_at"], 0);
        assert_eq!(first["out"], false);
        assert_eq!(first["runs_out_at"], Value::Null);
    }
    assert!(
        row(&status, "opencode")["limits"]
            .as_array()
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn egp8_models_lists_only_what_automatic_can_start() {
    let run = Run::start().await;
    let status = run.status().await;
    let offers = run.user.request("models.list", Value::Null).await.unwrap();
    let offered: Vec<Value> = offers["engines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|offer| offer["id"] == "claude-code")
        .unwrap()["models"]
        .as_array()
        .unwrap()
        .iter()
        .map(|model| model["label"].clone())
        .collect();
    assert!(!offered.is_empty());
    assert_eq!(
        row(&status, "claude-code")["models"].as_array().unwrap(),
        &offered
    );
}

#[tokio::test(flavor = "multi_thread")]
async fn egp8_opencode_lists_only_its_free_models() {
    let run = Run::start().await;
    let status = run.status().await;
    let models = row(&status, "opencode")["models"].as_array().unwrap();
    let offers = run.user.request("models.list", Value::Null).await.unwrap();
    let free: Vec<Value> = offers["engines"]
        .as_array()
        .unwrap()
        .iter()
        .find(|offer| offer["id"] == "opencode")
        .unwrap()["models"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|model| model["id"].as_str().unwrap().ends_with("-free"))
        .map(|model| model["label"].clone())
        .collect();
    assert_eq!(models, &free);
}

const STUB_HEAD: &str = r#"echo "$@" >> "$(dirname "$0")/claude-args"
if [ "$1 $2" = "auth login" ]; then exit 0; fi"#;

fn stub_args(run: &Run) -> String {
    std::fs::read_to_string(run.dir.path().join("claude-args")).unwrap_or_default()
}

async fn signed_in_settles(run: &Run) -> Value {
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            ticks.tick().await;
            let status = run.status().await;
            if !row(&status, "claude-code")["signed_in"].is_null() {
                return status;
            }
        }
    })
    .await
    .unwrap()
}

#[tokio::test(flavor = "multi_thread")]
async fn egp9_an_email_in_the_claude_answer_is_in_no_reply_or_log() {
    let body = format!(
        "{STUB_HEAD}\nif [ \"$1 $2\" = \"auth status\" ]; then printf '%s' '{{\"loggedIn\":false,\"email\":\"secret.person@example.com\",\"orgName\":\"Acme Secret Org\"}}'; exit 1; fi\nexit 1"
    );
    let mut run = Run::start_with(Some(&body)).await;
    let status = signed_in_settles(&run).await;
    assert_eq!(row(&status, "claude-code")["signed_in"], false);
    assert_eq!(row(&status, "claude-code")["failed"], Value::Null);
    let reply = run.status().await.to_string();
    assert!(!reply.contains("secret.person") && !reply.contains("Acme Secret"));
    let mut stderr = run.daemon.as_mut().unwrap().stderr.take().unwrap();
    run.daemon = None;
    let mut log = String::new();
    std::io::Read::read_to_string(&mut stderr, &mut log).unwrap();
    assert!(!log.contains("secret.person") && !log.contains("Acme Secret"));
    assert!(!stub_args(&run).contains("-p /usage"));
}

#[tokio::test(flavor = "multi_thread")]
async fn egp9_the_check_never_delays_the_page_or_a_start() {
    let body = format!("{STUB_HEAD}\nsleep 8");
    let run = Run::start_with(Some(&body)).await;
    let begun = std::time::Instant::now();
    let status = run.status().await;
    assert!(begun.elapsed() < Duration::from_secs(3));
    assert_eq!(row(&status, "claude-code")["signed_in"], Value::Null);
    let begun = std::time::Instant::now();
    run.status().await;
    assert!(begun.elapsed() < Duration::from_secs(3));
}

#[tokio::test(flavor = "multi_thread")]
async fn egp10_sign_in_opens_a_terminal_and_returns_its_id() {
    let body = format!("{STUB_HEAD}\nexit 1");
    let run = Run::start_with(Some(&body)).await;
    let opened = run
        .user
        .request("engines.signIn", json!({"engine": "claude-code"}))
        .await
        .unwrap();
    let id = opened["terminal_id"].as_str().unwrap().to_owned();
    let terminals = run
        .user
        .request("terminal.list", Value::Null)
        .await
        .unwrap();
    assert!(terminals.as_array().unwrap().iter().any(|t| t["id"] == id));
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    tokio::time::timeout(Duration::from_secs(10), async {
        while !stub_args(&run).lines().any(|line| line == "auth login") {
            ticks.tick().await;
        }
    })
    .await
    .unwrap();
}

#[tokio::test(flavor = "multi_thread")]
async fn egp10_an_engine_not_installed_is_refused_and_starts_nothing() {
    let run = Run::start().await;
    let error = run
        .user
        .request("engines.signIn", json!({"engine": "opencode"}))
        .await
        .unwrap_err();
    assert_eq!(error.message, "OpenCode is not installed.");
    let terminals = run
        .user
        .request("terminal.list", Value::Null)
        .await
        .unwrap();
    assert!(terminals.as_array().unwrap().is_empty());
}

#[tokio::test(flavor = "multi_thread")]
async fn egp10_an_agent_cannot_call_sign_in() {
    let run = Run::start().await;
    let door = run
        .user
        .request("rail.createWorkstream", json!({"name": "other"}))
        .await
        .unwrap();
    let child = run
        .user
        .request("agent.spawn", json!({"cwd": run.dir.path()}))
        .await
        .unwrap();
    run.node(&child["id"]).await;
    let agent = Client::connect(&run.daemon.as_ref().unwrap().socket)
        .await
        .unwrap();
    agent
        .request(
            "daemon.identify",
            json!({"actor":{"kind":"agent","id":child["id"],"parent":door["id"]}}),
        )
        .await
        .unwrap();
    let error = agent
        .request("engines.signIn", json!({"engine": "claude-code"}))
        .await
        .unwrap_err();
    assert_eq!(error.code, rpc::code::FORBIDDEN);
    assert!(!stub_args(&run).contains("auth login"));
}

#[tokio::test(flavor = "multi_thread")]
async fn egp11_every_row_carries_its_install_page() {
    let run = Run::start().await;
    let status = run.status().await;
    for engine in ["claude-code", "codex", "agy", "opencode"] {
        assert!(
            row(&status, engine)["install_url"]
                .as_str()
                .unwrap()
                .starts_with("https://")
        );
    }
}
