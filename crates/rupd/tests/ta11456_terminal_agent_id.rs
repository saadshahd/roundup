#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/rupd_harness.rs"]
mod rupd_harness;

use std::path::{Path, PathBuf};
use std::time::Duration;

use rpc::Client;
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(30);

struct World {
    daemon: rupd_harness::Rupd,
    dir: tempfile::TempDir,
    _data: tempfile::TempDir,
    user: Client,
}

impl World {
    async fn start() -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let rup = rupd.with_file_name("rup");
        assert!(rup.is_file(), "cargo build -p rup first");
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
        let wrapper = dir.path().join("claude");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nprintf 'WORD%s ' \"$ROUNDUP_AGENT\"\nexec {} \"$@\"\n",
                fake.display()
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            &wrapper,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let daemon = rupd_harness::start(&rupd, dir.path(), true, |command| {
            command
                .current_dir(dir.path())
                .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
                .env("ROUNDUP_RUP_BIN", &rup)
                .env("ROUNDUP_CLAUDE_BIN", &wrapper)
                .env("FAKE_CLAUDE_LAUNCH_LOG", dir.path().join("launch"))
                .env("FAKE_CLAUDE_INPUT_LOG", dir.path().join("input"))
                .env("ROUNDUP_DATA_DIR", data.path());
        });
        let user = Client::connect(&daemon.socket).await.unwrap();
        Self {
            daemon,
            dir,
            _data: data,
            user,
        }
    }

    async fn as_agent(&self, id: &str) -> Client {
        let client = Client::connect(&self.daemon.socket).await.unwrap();
        client
            .request(
                "daemon.identify",
                json!({"actor":{"kind":"agent","id":id,"parent":null}}),
            )
            .await
            .unwrap();
        client
    }

    async fn workstream(&self, name: &str) -> String {
        let node = self
            .user
            .request("rail.createWorkstream", json!({"name":name,"parent":null}))
            .await
            .unwrap();
        node["id"].as_str().unwrap().to_owned()
    }

    async fn spawn(&self, by: &Client, parent: &str) -> String {
        let mut params = json!({"cwd":self.dir.path(),"prompt":null,"parent":parent});
        if !std::ptr::eq(by, &self.user) {
            params["role"] = json!("job");
        }
        let node = by.request("agent.spawn", params).await.unwrap();
        node["id"].as_str().unwrap().to_owned()
    }

    async fn terminal_of(&self, id: &str) -> String {
        let tree = self.user.request("rail.tree", Value::Null).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .and_then(|n| n["terminal_id"].as_str())
            .unwrap()
            .to_owned()
    }

    async fn name_of(&self, id: &str) -> String {
        let tree = self.user.request("rail.tree", Value::Null).await.unwrap();
        tree.as_array()
            .unwrap()
            .iter()
            .find(|n| n["id"] == id)
            .and_then(|n| n["name"].as_str())
            .unwrap()
            .to_owned()
    }

    async fn pane(&self, agent: &str) -> String {
        let id = self.terminal_of(agent).await;
        let mut ticks = tokio::time::interval(Duration::from_millis(20));
        tokio::time::timeout(BOUND, async {
            loop {
                ticks.tick().await;
                let screen = self
                    .user
                    .request("terminal.screen", json!({"id":id}))
                    .await
                    .unwrap();
                if screen.to_string().contains(&format!("WORD{agent}")) {
                    return id.clone();
                }
            }
        })
        .await
        .expect("the pane printed its word")
    }
}

const TOOLS: [&str; 4] = [
    "terminal.search",
    "terminal.read",
    "terminal.snapshot",
    "terminal.screen",
];

fn call(method: &str, id: &str) -> (String, Value) {
    let params = match method {
        "terminal.search" => json!({"id":id,"pattern":"WORD"}),
        "terminal.read" => json!({"id":id,"after":0}),
        _ => json!({"id":id}),
    };
    (method.to_owned(), params)
}

async fn failure(client: &Client, method: &str, id: &str) -> String {
    let (method, params) = call(method, id);
    client
        .request(&method, params)
        .await
        .expect_err(&method)
        .to_string()
}

impl World {
    async fn terminal_ids(&self) -> Vec<String> {
        let list = self
            .user
            .request("terminal.list", Value::Null)
            .await
            .unwrap();
        list.as_array()
            .unwrap()
            .iter()
            .map(|t| t["id"].as_str().unwrap().to_owned())
            .collect()
    }

    async fn agent_clear_of_terminals(&self, by: &Client, parent: &str) -> String {
        for _ in 0..4 {
            self.workstream("pad").await;
        }
        let id = self.spawn(by, parent).await;
        assert!(
            !self.terminal_ids().await.contains(&id),
            "{id} is a Terminal id"
        );
        id
    }
}

#[tokio::test]
async fn ta11456a_an_unknown_terminal_id_says_it_is_not_a_terminal() {
    let w = World::start().await;
    for method in TOOLS {
        let message = failure(&w.user, method, "99999").await;
        assert!(message.contains("terminal 99999"), "{method}: {message}");
        assert!(message.contains("rail.tree"), "{method}: {message}");
        assert!(message.contains("-32001"), "{method}: {message}");
        assert!(!message.contains("terminal_id is"), "{method}: {message}");
    }
}

#[tokio::test]
async fn ta11685_a_gone_terminal_id_says_to_read_the_rail_again() {
    let w = World::start().await;
    for method in TOOLS {
        let message = failure(&w.user, method, "99999").await;
        assert!(message.contains("-32001"), "{method}: {message}");
        assert!(
            message.contains("may have ended and been removed since rail.tree was read"),
            "{method}: {message}"
        );
        assert!(
            message.contains("read rail.tree again"),
            "{method}: {message}"
        );
    }
}

#[tokio::test]
async fn ta11986_id_zero_is_answered_like_any_unknown_id() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    w.agent_clear_of_terminals(&w.user, &m).await;
    let terminals = w.terminal_ids().await;
    for method in TOOLS {
        let zero = failure(&w.user, method, "0").await;
        let unused = failure(&w.user, method, "99999").await;
        assert!(zero.contains("-32001"), "{method}: {zero}");
        assert!(zero.contains("read rail.tree again"), "{method}: {zero}");
        assert_eq!(zero, unused.replace("99999", "0"), "{method}");
        assert_eq!(w.terminal_ids().await, terminals, "{method}");
    }
}

#[tokio::test]
async fn ta11456a_an_agent_id_names_that_agents_terminal() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    let agent = w.agent_clear_of_terminals(&w.user, &m).await;
    let terminal = w.terminal_of(&agent).await;
    let name = w.name_of(&agent).await;
    let terminals = w.terminal_ids().await;
    for method in TOOLS {
        let message = failure(&w.user, method, &agent).await;
        assert!(message.contains("rail.tree"), "{method}: {message}");
        assert!(message.contains("-32001"), "{method}: {message}");
        assert!(
            !message.contains("read rail.tree again"),
            "{method}: {message}"
        );
        assert!(
            message.contains(&format!("terminal {agent};")),
            "{method}: {message}"
        );
        assert!(
            message.contains(&format!("Agent {agent} is {name}")),
            "{method}: {message}"
        );
        assert!(
            message.contains(&format!("terminal_id is {terminal}")),
            "{method}: {message}"
        );
        assert_eq!(w.terminal_ids().await, terminals, "{method}");
    }
}

#[tokio::test]
async fn ta11456a_an_agent_outside_reach_is_not_named() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    let other = w.workstream("w2").await;
    let watcher = w.spawn(&w.user, &m).await;
    let stranger = w.agent_clear_of_terminals(&w.user, &other).await;
    let as_m = w.as_agent(&watcher).await;
    for method in TOOLS {
        let message = failure(&as_m, method, &stranger).await;
        assert!(message.contains("rail.tree"), "{method}: {message}");
        assert!(!message.contains("terminal_id is"), "{method}: {message}");
    }
}

#[tokio::test]
async fn ta11748_an_agent_outside_reach_gets_the_message_of_an_unknown_id() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    let other = w.workstream("w2").await;
    let watcher = w.spawn(&w.user, &m).await;
    let stranger = w.agent_clear_of_terminals(&w.user, &other).await;
    let as_m = w.as_agent(&watcher).await;
    for method in TOOLS {
        let outside = failure(&as_m, method, &stranger)
            .await
            .replace(&stranger, "<id>");
        let unknown = failure(&as_m, method, "99999")
            .await
            .replace("99999", "<id>");
        assert_eq!(outside, unknown, "{method}");
        assert!(outside.contains("read rail.tree again"), "{method}");
    }
}

#[tokio::test]
async fn ta11456b_the_terminal_id_still_searches() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    let agent = w.agent_clear_of_terminals(&w.user, &m).await;
    let pane = w.pane(&agent).await;
    assert_ne!(pane, agent);
    for method in TOOLS {
        let (method, params) = call(method, &pane);
        let got = w.user.request(&method, params).await.expect(&method);
        assert!(
            got.to_string().contains(&format!("WORD{agent}")) || method == "terminal.snapshot",
            "{method}: {got}"
        );
    }
}

#[tokio::test]
async fn ta11456b_an_agent_id_never_resolves_to_a_terminal() {
    let w = World::start().await;
    let m = w.workstream("w1").await;
    let agent = w.agent_clear_of_terminals(&w.user, &m).await;
    w.pane(&agent).await;
    let message = failure(&w.user, "terminal.search", &agent).await;
    assert!(message.contains(&format!("terminal {agent}")), "{message}");
    assert!(!message.contains(&format!("WORD{agent}")), "{message}");
}

#[tokio::test]
async fn ta12530_the_daemon_says_to_pass_the_terminal_id_when_id_is_missing() {
    let w = World::start().await;
    let agent = "1134";
    let before = w.terminal_ids().await;
    for method in TOOLS {
        let error = w
            .user
            .request(method, json!({"agent": agent, "pattern": "WORD"}))
            .await
            .expect_err(method)
            .to_string();
        assert!(error.contains("-32602"), "{method}: {error}");
        assert!(error.contains("missing field `id`"), "{method}: {error}");
        assert!(
            error.contains("`terminal_id`") && error.contains("`rail.tree`"),
            "{method}: {error}"
        );
        assert_eq!(error.matches("`rail.tree`").count(), 1, "{method}: {error}");
    }
    assert_eq!(w.terminal_ids().await, before);
}
