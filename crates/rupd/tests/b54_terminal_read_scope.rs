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

struct Rail {
    m: String,
    c: String,
    g: String,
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

    async fn rail(&self) -> Rail {
        let m = self.workstream("w1").await;
        self.user
            .request("rail.startDoor", json!({"id":m}))
            .await
            .unwrap();
        let as_m = self.as_agent(&m).await;
        let c = self.spawn(&as_m, &m).await;
        let as_c = self.as_agent(&c).await;
        let g = self.spawn(&as_c, &c).await;
        Rail { m, c, g }
    }

    async fn pane(&self, agent: &str) -> String {
        let id = self.terminal_of(agent).await;
        tokio::time::timeout(BOUND, async {
            loop {
                let screen = self
                    .user
                    .request("terminal.screen", json!({"id":id}))
                    .await
                    .unwrap();
                if screen.to_string().contains(&format!("WORD{agent}")) {
                    return id.clone();
                }
                tokio::time::sleep(Duration::from_millis(20)).await;
            }
        })
        .await
        .expect("the pane printed its word")
    }

    fn typed(&self) -> String {
        std::fs::read_to_string(self.dir.path().join("input")).unwrap_or_default()
    }

    async fn settled_typed(&self) -> String {
        let mut last = self.typed();
        let mut quiet = 0;
        rupd::test_support::within("typed input to settle", BOUND, async {
            loop {
                tokio::time::sleep(Duration::from_millis(500)).await;
                let now = self.typed();
                if now == last {
                    quiet += 1;
                    if quiet == 4 {
                        return now;
                    }
                } else {
                    quiet = 0;
                    last = now;
                }
            }
        })
        .await
    }
}

fn reads(id: &str) -> [(&'static str, Value); 4] {
    [
        ("terminal.screen", json!({"id":id})),
        ("terminal.read", json!({"id":id,"after":0})),
        ("terminal.search", json!({"id":id,"pattern":"WORD"})),
        ("terminal.snapshot", json!({"id":id})),
    ]
}

async fn reads_ok(client: &Client, agent: &str, id: &str) {
    for (method, params) in reads(id) {
        let got = client.request(method, params).await.expect(method);
        assert!(
            got.to_string().contains(&format!("WORD{agent}")) || method == "terminal.snapshot",
            "{method}: {got}"
        );
    }
}

#[tokio::test]
async fn b54_a_door_reads_its_own_child_terminal() {
    let w = World::start().await;
    let r = w.rail().await;
    let pane = w.pane(&r.c).await;
    let typed = w.settled_typed().await;
    reads_ok(&w.as_agent(&r.m).await, &r.c, &pane).await;
    assert_eq!(w.typed(), typed);
    reads_ok(&w.user, &r.c, &pane).await;
}

#[tokio::test]
async fn b54_a_door_reads_a_grandchild_terminal() {
    let w = World::start().await;
    let r = w.rail().await;
    let pane = w.pane(&r.g).await;
    let typed = w.settled_typed().await;
    reads_ok(&w.as_agent(&r.m).await, &r.g, &pane).await;
    assert_eq!(w.typed(), typed);
}

#[tokio::test]
async fn b54_an_unknown_id_is_not_found_before_forbidden() {
    let w = World::start().await;
    let r = w.rail().await;
    let as_m = w.as_agent(&r.m).await;
    for (method, params) in reads("99999") {
        let err = as_m.request(method, params).await.expect_err(method);
        assert!(err.to_string().contains("terminal 99999"), "{err}");
        assert!(!err.to_string().contains("not started by"), "{err}");
    }
}

async fn own_pane(w: &World) -> (Client, String, String) {
    let r = w.rail().await;
    let pane = w.pane(&r.c).await;
    (w.as_agent(&r.c).await, r.c, pane)
}

#[tokio::test]
async fn ap10_an_agent_resizes_and_shows_its_own_terminal() {
    let w = World::start().await;
    let (agent, _, pane) = own_pane(&w).await;
    let typed = w.settled_typed().await;
    let resize = json!({"id":pane,"cols":100,"rows":30});
    assert_eq!(
        agent
            .request("terminal.resize", resize.clone())
            .await
            .unwrap(),
        w.user.request("terminal.resize", resize).await.unwrap()
    );
    let show = json!({"id":pane});
    assert_eq!(
        agent.request("terminal.show", show.clone()).await.unwrap(),
        w.user.request("terminal.show", show).await.unwrap()
    );
    assert_eq!(w.settled_typed().await, typed);
}

#[tokio::test]
async fn ap10_an_agent_may_not_kill_its_own_terminal() {
    let w = World::start().await;
    let (agent, _, pane) = own_pane(&w).await;
    let err = agent
        .request("terminal.kill", json!({"id":pane}))
        .await
        .expect_err("kill");
    assert!(
        err.to_string().contains("may not use its own Terminal"),
        "{err}"
    );
    w.user
        .request("terminal.screen", json!({"id":pane}))
        .await
        .unwrap();
}

#[tokio::test]
async fn ap10_an_agent_may_not_close_its_own_terminal() {
    let w = World::start().await;
    let (agent, id, pane) = own_pane(&w).await;
    let err = agent
        .request("terminal.close", json!({"id":pane}))
        .await
        .expect_err("close");
    assert!(
        err.to_string().contains(&format!("rup agent stop {id}")),
        "{err}"
    );
    w.user
        .request("terminal.screen", json!({"id":pane}))
        .await
        .unwrap();
}

#[tokio::test]
async fn ap10_an_unknown_terminal_is_not_found_for_the_four() {
    let w = World::start().await;
    let (agent, _, _) = own_pane(&w).await;
    for (method, params) in [
        ("terminal.resize", json!({"id":"99999","cols":80,"rows":24})),
        ("terminal.show", json!({"id":"99999"})),
        ("terminal.kill", json!({"id":"99999"})),
        ("terminal.close", json!({"id":"99999"})),
    ] {
        let err = agent.request(method, params).await.expect_err(method);
        assert!(
            err.to_string().contains("terminal 99999"),
            "{method}: {err}"
        );
    }
}

#[tokio::test]
async fn ap9_an_agent_reads_its_own_terminal() {
    let w = World::start().await;
    let r = w.rail().await;
    let pane = w.pane(&r.c).await;
    let typed = w.settled_typed().await;
    let as_c = w.as_agent(&r.c).await;
    reads_ok(&as_c, &r.c, &pane).await;
    for (method, params) in reads(&pane) {
        let own = as_c.request(method, params.clone()).await.expect(method);
        let user = w.user.request(method, params).await.expect(method);
        assert_eq!(own, user, "{method}");
    }
    for (method, params) in reads("99999") {
        let err = as_c.request(method, params).await.expect_err(method);
        assert!(err.to_string().contains("terminal 99999"), "{err}");
    }
    assert_eq!(w.typed(), typed);
}

#[tokio::test]
async fn ap9_an_agent_may_not_write_its_own_terminal() {
    let w = World::start().await;
    let r = w.rail().await;
    let pane = w.pane(&r.c).await;
    let typed = w.settled_typed().await;
    let err = w
        .as_agent(&r.c)
        .await
        .request("terminal.write", json!({"id":pane,"data":"eA=="}))
        .await
        .expect_err("write");
    assert!(
        err.to_string().contains("may not use its own Terminal"),
        "{err}"
    );
    assert_eq!(w.settled_typed().await, typed);
}
