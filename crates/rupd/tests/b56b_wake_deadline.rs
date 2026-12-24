use crate::rupd_harness;
use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::EventData;
use contracts::agent::{RailNode, SignalParams};
use rpc::{Client, code};
use serde_json::{Value, json};

const BOUND: Duration = Duration::from_secs(30);
const MINUTE_MS: i64 = 60_000;
const WAITER_PROMPT: &str = "Wait for updates";

struct Scene {
    daemon: rupd_harness::Rupd,
    dir: tempfile::TempDir,
    _data: tempfile::TempDir,
    clock: PathBuf,
    prompts: PathBuf,
    user: Client,
    door: String,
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
            dir,
            _data: data,
            clock,
            prompts,
            user,
            door,
            a,
            b,
            w,
            as_w,
        }
    }

    async fn working(&self, name: &str) -> String {
        let mut sub = Client::connect(&self.daemon.socket).await.unwrap();
        sub.request("events.subscribe", Value::Null).await.unwrap();
        let id = spawn_named(&self.user, self.dir.path(), name, Some(&self.door)).await;
        started(&self.user, &mut sub, &[&id]).await;
        drive(&self.user, &id, "UserPromptSubmit").await;
        id
    }

    fn set_clock(&self, ms: i64) {
        std::fs::write(&self.clock, ms.to_string()).unwrap();
    }

    async fn wake_notes(&self, to: &str) -> Vec<Value> {
        let listed = self
            .user
            .request("message.list", json!({ "to": to }))
            .await
            .unwrap();
        listed
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["body"].as_str().unwrap().starts_with("[wake]"))
            .cloned()
            .collect()
    }

    async fn wait_wake_notes(&self, to: &str, least: usize) -> Vec<Value> {
        let mut sub = Client::connect(&self.daemon.socket).await.unwrap();
        sub.request("events.subscribe", Value::Null).await.unwrap();
        tokio::time::timeout(BOUND, async {
            loop {
                let found = self.wake_notes(to).await;
                if found.len() >= least {
                    return found;
                }
                sub.next_event().await.expect("event stream stayed open");
            }
        })
        .await
        .expect("expected wake notes in time")
    }

    async fn still_wake_notes(&self, to: &str, count: usize) {
        tokio::time::sleep(Duration::from_millis(300)).await;
        assert_eq!(self.wake_notes(to).await.len(), count);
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

#[tokio::test]
async fn b56a_within_outside_1_to_1440_is_invalid_params_and_saves_nothing() {
    let s = Scene::start(1_000).await;
    for bad in [json!(0), json!(1441), json!(-3), json!(1.5)] {
        let err = s
            .as_w
            .request("agent.wake", json!({ "ids": [s.a], "within": bad }))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS, "bad={bad}: {err}");
    }
    let r1 = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 1 }))
        .await
        .unwrap();
    assert_eq!(r1["fired"], false);
    assert_eq!(r1["why"], "already working");
    let r2 = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 1440 }))
        .await
        .unwrap();
    assert_eq!(r2["fired"], false);
    let c = s.working("gamma").await;
    let d = s.working("delta").await;
    let lists: [Vec<&String>; 8] = [
        vec![&s.b],
        vec![&c],
        vec![&d],
        vec![&s.a, &s.b],
        vec![&s.a, &c],
        vec![&s.a, &d],
        vec![&s.b, &c],
        vec![&s.b, &d],
    ];
    for list in &lists[..7] {
        s.as_w
            .request("agent.wake", json!({ "ids": list, "within": 10 }))
            .await
            .unwrap();
    }
    let ninth = s
        .as_w
        .request("agent.wake", json!({ "ids": lists[7], "within": 10 }))
        .await
        .unwrap_err();
    assert_eq!(ninth.code, code::CONFLICT);
}

#[tokio::test]
async fn b56b_the_deadline_sends_one_note_with_kind_held_and_last() {
    let s = Scene::start(1_000).await;
    s.set_clock(1_000 + 2 * MINUTE_MS);
    let reply = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 5 }))
        .await
        .unwrap();
    assert_eq!(reply["fired"], false);
    s.still_wake_notes(&s.w, 0).await;

    s.set_clock(1_000 + 7 * MINUTE_MS);
    let notes = s.wait_wake_notes(&s.w, 1).await;
    assert_eq!(notes.len(), 1);
    let note = &notes[0];
    assert_eq!(note["kind"], "note");
    assert_eq!(note["from"]["id"], "rupd");
    let body = note["body"].as_str().unwrap();
    assert!(body.starts_with("[wake] deadline\n"), "{body}");
    assert!(
        body.contains("alpha is working\n  held: 7m\n  last: "),
        "{body}"
    );
    assert!(body.lines().all(|line| line.len() <= 512), "{body}");

    let id = note["id"].as_u64().unwrap();
    let mut sub = Client::connect(&s.daemon.socket).await.unwrap();
    sub.request("events.subscribe", Value::Null).await.unwrap();
    tokio::time::timeout(BOUND, async {
        loop {
            let msg = s
                .user
                .request("message.get", json!({ "id": id }))
                .await
                .unwrap();
            if msg["status"] == "delivered" {
                return;
            }
            sub.next_event().await.expect("event stream stayed open");
        }
    })
    .await
    .expect("deadline note delivered to waiter inbox");
    let prompts = std::fs::read_to_string(&s.prompts).unwrap_or_default();
    assert!(prompts.contains("[wake] deadline"), "{prompts}");
}

#[tokio::test]
async fn b56b_a_deadline_note_is_marked_and_a_finish_note_is_not() {
    let s = Scene::start(10_000).await;
    s.as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 5 }))
        .await
        .unwrap();
    s.as_w
        .request("agent.wake", json!({ "ids": [s.b], "within": 10 }))
        .await
        .unwrap();
    drive(&s.user, &s.b, "Stop").await;
    let first = s.wait_wake_notes(&s.w, 1).await;
    let finish_body = first[0]["body"].as_str().unwrap();
    assert!(finish_body.starts_with("[wake]\n"), "{finish_body}");
    assert!(!finish_body.contains("deadline"), "{finish_body}");

    s.set_clock(10_000 + 11 * MINUTE_MS);
    let both = s.wait_wake_notes(&s.w, 2).await;
    let deadline_body = both[1]["body"].as_str().unwrap();
    assert!(
        deadline_body.starts_with("[wake] deadline\n"),
        "{deadline_body}"
    );
    assert!(
        deadline_body.contains("alpha is working"),
        "{deadline_body}"
    );
    s.still_wake_notes(&s.w, 2).await;
}

#[tokio::test]
async fn b56b_a_finish_and_the_deadline_at_one_moment_make_one_note() {
    let s1 = Scene::start(10_000).await;
    s1.as_w
        .request("agent.wake", json!({ "ids": [s1.a], "within": 5 }))
        .await
        .unwrap();
    drive(&s1.user, &s1.a, "Stop").await;
    s1.set_clock(10_000 + 5 * MINUTE_MS);
    let notes1 = s1.wait_wake_notes(&s1.w, 1).await;
    s1.still_wake_notes(&s1.w, 1).await;
    let body1 = notes1[0]["body"].as_str().unwrap();
    assert!(body1.starts_with("[wake]\n"), "{body1}");
    assert!(!body1.contains("deadline"), "{body1}");

    let s2 = Scene::start(10_000).await;
    s2.as_w
        .request("agent.wake", json!({ "ids": [s2.a], "within": 5 }))
        .await
        .unwrap();
    s2.set_clock(10_000 + 5 * MINUTE_MS);
    let notes2 = s2.wait_wake_notes(&s2.w, 1).await;
    drive(&s2.user, &s2.a, "Stop").await;
    s2.still_wake_notes(&s2.w, 1).await;
    let body2 = notes2[0]["body"].as_str().unwrap();
    assert!(body2.starts_with("[wake] deadline\n"), "{body2}");
}

#[tokio::test]
async fn b56b_a_fired_deadline_never_fires_again() {
    let s = Scene::start(10_000).await;
    s.as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 5 }))
        .await
        .unwrap();
    s.set_clock(10_000 + 5 * MINUTE_MS);
    let fired = s.wait_wake_notes(&s.w, 1).await;
    assert!(
        fired[0]["body"]
            .as_str()
            .unwrap()
            .starts_with("[wake] deadline")
    );

    drive(&s.user, &s.a, "Stop").await;
    drive(&s.user, &s.a, "UserPromptSubmit").await;
    drive(&s.user, &s.a, "Stop").await;
    s.still_wake_notes(&s.w, 1).await;

    drive(&s.user, &s.a, "UserPromptSubmit").await;
    let again = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 5 }))
        .await
        .unwrap();
    assert_eq!(again["fired"], false);
}

#[tokio::test]
async fn b56b_the_deadline_note_is_outside_b22_and_b1s_32() {
    let s = Scene::start(10_000).await;
    drive(&s.user, &s.w, "UserPromptSubmit").await;
    let as_a = s.as_agent(&s.a).await;
    for i in 0..32 {
        as_a.request(
            "message.send",
            json!({ "to": s.w, "kind": "note", "body": format!("fill-{i}") }),
        )
        .await
        .unwrap();
    }
    as_a.request(
        "message.send",
        json!({ "to": s.w, "kind": "note", "body": "thirty-third" }),
    )
    .await
    .unwrap();

    let c = s.working("gamma").await;
    let (a, b) = (&s.a, &s.b);
    let lists = [vec![a], vec![b], vec![&c], vec![a, b], vec![a, &c]];
    let mut now = 10_000;
    for wave in 0..2 {
        for list in &lists {
            s.as_w
                .request("agent.wake", json!({ "ids": list, "within": 1 }))
                .await
                .unwrap();
        }
        now += MINUTE_MS;
        s.set_clock(now);
        s.wait_wake_notes(&s.w, (wave + 1) * 5).await;
    }
    let notes = s.wake_notes(&s.w).await;
    assert_eq!(notes.len(), 10);
    assert!(
        notes
            .iter()
            .all(|n| n["body"].as_str().unwrap().starts_with("[wake] deadline"))
    );
}

#[tokio::test]
async fn dsg1_a_short_within_on_a_long_working_child_does_not_fire_at_once() {
    let s = Scene::start(1_000).await;
    s.set_clock(1_000 + 90 * MINUTE_MS);
    let reply = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 5 }))
        .await
        .unwrap();
    assert_eq!(reply["fired"], false);
    assert!(reply["why"].as_str().is_some());
    s.still_wake_notes(&s.w, 0).await;

    s.set_clock(1_000 + 600 * MINUTE_MS);
    let reply = s
        .as_w
        .request("agent.wake", json!({ "ids": [s.b] }))
        .await
        .unwrap();
    assert_eq!(reply["fired"], false);
    s.still_wake_notes(&s.w, 1).await;
}

#[tokio::test]
async fn dsg1_the_deadline_fires_once_at_the_request_plus_within() {
    let s = Scene::start(1_000).await;
    s.set_clock(1_000 + 90 * MINUTE_MS);
    s.as_w
        .request("agent.wake", json!({ "ids": [s.a], "within": 5 }))
        .await
        .unwrap();
    s.set_clock(1_000 + 94 * MINUTE_MS);
    s.still_wake_notes(&s.w, 0).await;

    s.set_clock(1_000 + 95 * MINUTE_MS);
    let notes = s.wait_wake_notes(&s.w, 1).await;
    let body = notes[0]["body"].as_str().unwrap();
    assert!(body.starts_with("[wake] deadline\n"), "{body}");
    assert!(body.contains("held: 95m"), "{body}");
    s.still_wake_notes(&s.w, 1).await;
}
