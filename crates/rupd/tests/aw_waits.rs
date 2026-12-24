use crate::rupd_harness;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::EventData;
use contracts::agent::{RailNode, SignalParams};
use rpc::{Client, code};
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(30);
const WAITER_PROMPT: &str = "Wait for updates";

struct Scene {
    daemon: rupd_harness::Rupd,
    _dir: tempfile::TempDir,
    _data: tempfile::TempDir,
    user: Client,
    a: String,
    b: String,
    w: String,
    as_w: Client,
}

impl Scene {
    async fn start(initial_clock: i64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        let clock = dir.path().join("clock");
        let prompts = dir.path().join("prompts.jsonl");
        std::fs::write(&clock, initial_clock.to_string()).unwrap();

        let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
        let rup = rupd.with_file_name("rup");
        assert!(rup.is_file(), "cargo build -p rup first");
        let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");

        let daemon = rupd_harness::start(&rupd, dir.path(), true, |command| {
            command
                .current_dir(dir.path())
                .env("CLAUDE_CONFIG_DIR", dir.path().join("claude-config"))
                .env("ROUNDUP_RUP_BIN", &rup)
                .env("ROUNDUP_CLAUDE_BIN", &fake)
                .env("ROUNDUP_DATA_DIR", data.path())
                .env("RUPD_MESSAGES_CLOCK", &clock)
                .env("RUPD_AGENTS_CLOCK", &clock)
                .env("FAKE_CLAUDE_PROMPT_LOG", &prompts);
        });
        let user = Client::connect(&daemon.socket).await.unwrap();
        let mut sub = Client::connect(&daemon.socket).await.unwrap();
        sub.request("events.subscribe", Value::Null).await.unwrap();
        let ws = user
            .request(
                "rail.createWorkstream",
                json!({ "name": "work", "parent": null }),
            )
            .await
            .unwrap();
        let door = ws["id"].as_str().unwrap().to_owned();
        user.request("rail.startDoor", json!({ "id": door }))
            .await
            .unwrap();
        let a = spawn_named(&user, dir.path(), "alpha", Some(&door)).await;
        let b = spawn_named(&user, dir.path(), "beta", Some(&door)).await;
        let w = user
            .request(
                "agent.spawn",
                json!({
                    "cwd": dir.path(),
                    "name": "waiter",
                    "prompt": WAITER_PROMPT
                }),
            )
            .await
            .unwrap()["id"]
            .as_str()
            .unwrap()
            .to_owned();
        started(&user, &mut sub, &[&a, &b, &w]).await;
        took_prompt(&user, &mut sub, &w, WAITER_PROMPT).await;
        for id in [&a, &b] {
            drive(&user, id, "UserPromptSubmit").await;
        }
        let as_w = Client::connect(&daemon.socket).await.unwrap();
        as_w.request(
            "daemon.identify",
            json!({ "actor": { "kind": "agent", "id": w, "parent": null } }),
        )
        .await
        .unwrap();
        Self {
            daemon,
            _dir: dir,
            _data: data,
            user,
            a,
            b,
            w,
            as_w,
        }
    }

    async fn as_agent(&self, id: &str) -> Client {
        let c = Client::connect(&self.daemon.socket).await.unwrap();
        c.request(
            "daemon.identify",
            json!({ "actor": { "kind": "agent", "id": id, "parent": null } }),
        )
        .await
        .unwrap();
        c
    }
}

async fn spawn_named(user: &Client, dir: &Path, name: &str, parent: Option<&str>) -> String {
    let node = user
        .request(
            "agent.spawn",
            json!({ "cwd": dir, "prompt": null, "parent": parent, "name": name }),
        )
        .await
        .unwrap();
    serde_json::from_value::<RailNode>(node).unwrap().base.id
}

async fn started(user: &Client, sub: &mut Client, ids: &[&String]) {
    let mut starred = std::collections::HashSet::new();
    tokio::time::timeout(BOUND, async {
        loop {
            let nodes: Vec<RailNode> =
                serde_json::from_value(user.request("rail.tree", Value::Null).await.unwrap())
                    .unwrap();
            let ready = |id: &&String| {
                nodes.iter().find(|n| n.id == **id).is_some_and(|n| {
                    n.has_conversation() && n.terminal_id().is_some_and(|t| starred.contains(&t))
                })
            };
            if ids.iter().all(ready) {
                return;
            }
            let event = sub.next_event().await.expect("event stream stayed open");
            if let EventData::TerminalTitle(title) = event.data
                && title.title.starts_with('✳')
            {
                starred.insert(title.id);
            }
        }
    })
    .await
    .expect("each Agent's fake claude finished starting");
}

async fn took_prompt(user: &Client, sub: &mut Client, id: &str, prompt: &str) {
    tokio::time::timeout(BOUND, async {
        loop {
            let listed = user
                .request("message.list", json!({ "to": id }))
                .await
                .unwrap();
            let delivered = listed.as_array().unwrap().iter().any(|m| {
                m["body"].as_str().unwrap().starts_with(prompt) && m["status"] == "delivered"
            });
            let nodes: Vec<RailNode> =
                serde_json::from_value(user.request("rail.tree", Value::Null).await.unwrap())
                    .unwrap();
            let idle = nodes
                .iter()
                .find(|n| n.id == id)
                .and_then(|n| n.status())
                .is_some_and(|st| st.kind == contracts::Kind::Idle);
            if delivered && idle {
                return;
            }
            sub.next_event().await.expect("event stream stayed open");
        }
    })
    .await
    .expect("the spawn prompt's turn ended");
}

async fn drive(user: &Client, id: &str, event: &str) {
    let nodes: Vec<RailNode> =
        serde_json::from_value(user.request("rail.tree", Value::Null).await.unwrap()).unwrap();
    let attempt = nodes
        .into_iter()
        .find(|n| n.id == id)
        .unwrap()
        .attempt()
        .unwrap();
    user.request(
        "agent.signal",
        SignalParams {
            id: id.to_owned(),
            attempt,
            payload: json!({ "hook_event_name": event }),
            report: None,
        },
    )
    .await
    .unwrap();
}

async fn node_of(s: &Scene, id: &str) -> RailNode {
    let nodes: Vec<RailNode> =
        serde_json::from_value(s.user.request("rail.tree", Value::Null).await.unwrap()).unwrap();
    nodes.into_iter().find(|n| n.id == id).unwrap()
}

async fn wait_for_waits(s: &Scene, id: &str, count: usize) -> RailNode {
    let mut sub = Client::connect(&s.daemon.socket).await.unwrap();
    sub.request("events.subscribe", Value::Null).await.unwrap();
    tokio::time::timeout(BOUND, async {
        loop {
            let node = node_of(s, id).await;
            if node.door().is_some_and(|d| d.waits.len() == count) {
                return node;
            }
            sub.next_event().await.expect("event stream stayed open");
        }
    })
    .await
    .expect("the rail listed the waits in time")
}

async fn ask_wake(s: &Scene) -> String {
    let reply = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.a] }))
        .await
        .unwrap();
    assert_eq!(reply["fired"], false);
    format!("wake:{}", reply["id"])
}

async fn stop_notes(s: &Scene) -> usize {
    s.user
        .request("message.list", json!({ "to": s.w }))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| {
            m["body"]
                .as_str()
                .unwrap()
                .starts_with("You stopped the wait")
        })
        .count()
}

#[tokio::test]
async fn aw1_a_wake_is_listed_endable_and_aw2_reads_blocked() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    let node = wait_for_waits(&s, &s.w, 1).await;
    let door = node.door().unwrap();
    assert_eq!(door.waits[0].id, wait);
    assert_eq!(door.waits[0].name, "alpha");
    assert!(door.waits[0].endable);
    assert_eq!(door.status.as_ref().unwrap().kind, contracts::Kind::Blocked);
}

#[tokio::test]
async fn aw3_ending_a_wake_writes_one_note_and_aw5_a_second_end_writes_none() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    let first = s
        .user
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap();
    assert_eq!(first["already_ended"], false);
    assert_eq!(stop_notes(&s).await, 1);
    let body = s
        .user
        .request("message.list", json!({ "to": s.w }))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["body"].as_str().unwrap().starts_with("You stopped"))
        .unwrap()["body"]
        .clone();
    assert_eq!(body, "You stopped the wait on alpha. Go on without it.");
    let second = s
        .user
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap();
    assert_eq!(second["already_ended"], true);
    assert_eq!(stop_notes(&s).await, 1);
}

#[tokio::test]
async fn aw4_an_agent_ends_its_own_wait_without_a_note_and_not_another_agents() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    let other = s.as_agent(&s.b).await;
    let err = other
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::FORBIDDEN);
    let own = s
        .as_w
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap();
    assert_eq!(own["already_ended"], false);
    assert_eq!(stop_notes(&s).await, 0);
}

#[tokio::test]
async fn aw6_a_shell_is_refused_with_the_reason() {
    let s = Scene::start(1_000).await;
    let err = s
        .user
        .request("agent.wait_end", json!({ "id": s.w, "wait": "shell:0" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    let err = s
        .user
        .request(
            "agent.wait_end",
            json!({ "id": "nobody", "wait": "wake:1" }),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
}
