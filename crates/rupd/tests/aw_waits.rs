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
    dir: tempfile::TempDir,
    data: tempfile::TempDir,
    user: Client,
    a: String,
    b: String,
    w: String,
    as_w: Client,
}

fn launch(dir: &Path, data: &Path) -> rupd_harness::Rupd {
    let rupd = PathBuf::from(env!("CARGO_BIN_EXE_rupd"));
    let rup = rupd.with_file_name("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let fake = Path::new(env!("CARGO_MANIFEST_DIR")).join("../rup/tests/e2e/fake_claude.py");
    rupd_harness::start(&rupd, dir, true, |command| {
        command
            .current_dir(dir)
            .env("CLAUDE_CONFIG_DIR", dir.join("claude-config"))
            .env("ROUNDUP_RUP_BIN", &rup)
            .env("ROUNDUP_CLAUDE_BIN", &fake)
            .env("ROUNDUP_DATA_DIR", data)
            .env("RUPD_MESSAGES_CLOCK", dir.join("clock"))
            .env("RUPD_AGENTS_CLOCK", dir.join("clock"))
            .env("FAKE_CLAUDE_PROMPT_LOG", dir.join("prompts.jsonl"))
            .env("FAKE_CLAUDE_TOOL_SHELL", dir.join("tool-shell"));
    })
}

impl Scene {
    async fn start(initial_clock: i64) -> Self {
        let dir = tempfile::tempdir().unwrap();
        let data = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("clock"), initial_clock.to_string()).unwrap();
        let daemon = launch(dir.path(), data.path());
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
            data,
            user,
            a,
            b,
            w,
            as_w,
        }
    }

    async fn restart(&mut self) {
        let _ = self.daemon.child.kill();
        let _ = self.daemon.child.wait();
        let _ = std::fs::remove_file(&self.daemon.socket);
        self.daemon = launch(self.dir.path(), self.data.path());
        self.user = Client::connect(&self.daemon.socket).await.unwrap();
        self.as_w = self.as_agent(&self.w).await;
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

async fn until_kind(s: &Scene, id: &str, kind: contracts::Kind) {
    let mut sub = Client::connect(&s.daemon.socket).await.unwrap();
    sub.request("events.subscribe", Value::Null).await.unwrap();
    tokio::time::timeout(BOUND, async {
        loop {
            let node = node_of(s, id).await;
            if node.status().is_some_and(|st| st.kind == kind) {
                return;
            }
            sub.next_event().await.expect("event stream stayed open");
        }
    })
    .await
    .unwrap_or_else(|_| panic!("the Agent read {kind:?} in time"));
}

async fn kind_now(s: &Scene, id: &str) -> contracts::Kind {
    node_of(s, id).await.status().unwrap().kind
}

async fn ask_question(s: &Scene, to: &str) -> String {
    let sent = s
        .as_w
        .request(
            "message.send",
            json!({ "to": to, "kind": "question", "body": "which one?" }),
        )
        .await
        .unwrap();
    format!("ask:{}", sent["id"])
}

async fn messages_to(s: &Scene, id: &str) -> Vec<Value> {
    s.user
        .request("message.list", json!({ "to": id }))
        .await
        .unwrap()
        .as_array()
        .unwrap()
        .clone()
}

async fn body_of(s: &Scene, id: &str, start: &str) -> Vec<Value> {
    messages_to(s, id)
        .await
        .into_iter()
        .filter(|m| m["body"].as_str().unwrap().starts_with(start))
        .collect()
}

async fn end(s: &Scene, wait: &str) -> Value {
    s.user
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap()
}

#[tokio::test]
async fn aw1_an_agent_with_a_wake_an_ask_and_a_shell_lists_three_waits_two_endable() {
    use contracts::agent::WaitKind;
    let s = Scene::start(1_000).await;
    let wake = ask_wake(&s).await;
    let ask = ask_question(&s, "beta").await;
    std::fs::write(s.dir.path().join("clock"), "100000").unwrap();
    let marker = s.dir.path().join(format!("tool-shell-{}", s.w));
    std::fs::write(&marker, "").unwrap();
    let started = marker.with_extension("started");
    tokio::time::timeout(BOUND, async {
        let mut tick = tokio::time::interval(std::time::Duration::from_millis(50));
        while !started.exists() {
            tick.tick().await;
        }
    })
    .await
    .expect("the waiter's tool shell started in time");
    drive(&s.user, &s.w, "UserPromptSubmit").await;
    drive(&s.user, &s.w, "Stop").await;
    let node = wait_for_waits(&s, &s.w, 3).await;
    let listed = &node.door().unwrap().waits;
    let rows: Vec<_> = listed
        .iter()
        .map(|w| (w.id.as_str(), w.kind, w.name.as_str(), w.endable))
        .collect();
    assert_eq!(
        rows,
        [
            (wake.as_str(), WaitKind::Wake, "alpha", true),
            (ask.as_str(), WaitKind::Ask, "beta", true),
            ("shell:0", WaitKind::Shell, "shell", false),
        ]
    );
    assert_eq!(listed[2].command.as_deref(), Some("sleep 60"));
    assert_eq!(listed.iter().filter(|w| w.endable).count(), 2);
}

#[tokio::test]
async fn aw1_a_question_to_the_user_adds_no_wait() {
    let s = Scene::start(1_000).await;
    ask_question(&s, "you").await;
    ask_wake(&s).await;
    let node = wait_for_waits(&s, &s.w, 1).await;
    assert_eq!(node.door().unwrap().waits[0].name, "alpha");
}

#[tokio::test]
async fn aw1_a_change_of_waits_reaches_the_rail_event() {
    let s = Scene::start(1_000).await;
    let mut sub = Client::connect(&s.daemon.socket).await.unwrap();
    sub.request("events.subscribe", Value::Null).await.unwrap();
    let wake = ask_wake(&s).await;
    let mut seen = Vec::new();
    tokio::time::timeout(BOUND, async {
        loop {
            let event = sub.next_event().await.expect("event stream stayed open");
            let rail = matches!(event.data, EventData::RailChanged);
            seen.push(rail);
            if rail && node_of(&s, &s.w).await.door().unwrap().waits.len() == 1 {
                return;
            }
        }
    })
    .await
    .expect("a Rail event follows the new wait");
    end(&s, &wake).await;
    tokio::time::timeout(BOUND, async {
        loop {
            let event = sub.next_event().await.expect("event stream stayed open");
            if matches!(event.data, EventData::RailChanged)
                && node_of(&s, &s.w).await.door().unwrap().waits.is_empty()
            {
                return;
            }
        }
    })
    .await
    .expect("a Rail event follows the ended wait");
    assert!(seen.contains(&true));
}

#[tokio::test]
async fn aw2_an_idle_agent_with_an_open_wake_reads_blocked() {
    let s = Scene::start(1_000).await;
    assert_eq!(kind_now(&s, &s.w).await, contracts::Kind::Idle);
    ask_wake(&s).await;
    until_kind(&s, &s.w, contracts::Kind::Blocked).await;
    let node = node_of(&s, &s.w).await;
    assert_eq!(node.status().unwrap().label, "waits on alpha");
}

#[tokio::test]
async fn aw2_working_needs_you_and_error_keep_their_kind() {
    use contracts::Kind;
    let s = Scene::start(1_000).await;
    ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    drive(&s.user, &s.w, "UserPromptSubmit").await;
    until_kind(&s, &s.w, Kind::Working).await;
    assert_eq!(node_of(&s, &s.w).await.door().unwrap().waits.len(), 1);
    drive(&s.user, &s.w, "PermissionRequest").await;
    until_kind(&s, &s.w, Kind::NeedsYou).await;
    drive(&s.user, &s.w, "UserPromptSubmit").await;
    drive(&s.user, &s.w, "StopFailure").await;
    until_kind(&s, &s.w, Kind::Error).await;
    assert_eq!(node_of(&s, &s.w).await.door().unwrap().waits.len(), 1);
}

#[tokio::test]
async fn aw2_a_blocked_waiter_does_not_hold_back_a_wake_on_it() {
    let s = Scene::start(1_000).await;
    ask_wake(&s).await;
    until_kind(&s, &s.w, contracts::Kind::Blocked).await;
    let as_b = s.as_agent(&s.b).await;
    drive(&s.user, &s.b, "Stop").await;
    let reply = as_b
        .request("agent.wake", json!({ "ids": [s.w] }))
        .await
        .unwrap();
    assert_eq!(reply["fired"], true);
    assert_eq!(kind_now(&s, &s.w).await, contracts::Kind::Blocked);
}

#[tokio::test]
async fn aw3_ending_a_wake_writes_one_note_and_none_after_a_restart() {
    let mut s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    let ended = end(&s, &wait).await;
    assert_eq!(ended["already_ended"], false);
    let notes = body_of(&s, &s.w, "You stopped").await;
    assert_eq!(notes.len(), 1);
    assert_eq!(notes[0]["from"]["id"], "rupd");
    assert_eq!(notes[0]["kind"], "note");
    assert_eq!(
        notes[0]["body"],
        "You stopped the wait on alpha. Go on without it."
    );
    assert!(node_of(&s, &s.w).await.door().unwrap().waits.is_empty());
    s.restart().await;
    until_kind(&s, &s.w, contracts::Kind::Done).await;
    assert_eq!(end(&s, &wait).await["already_ended"], true);
    assert_eq!(body_of(&s, &s.w, "You stopped").await.len(), 1);
    assert!(node_of(&s, &s.w).await.door().unwrap().waits.is_empty());
}

#[tokio::test]
async fn aw3_ending_an_ask_writes_one_note() {
    let s = Scene::start(1_000).await;
    let wait = ask_question(&s, "beta").await;
    let node = wait_for_waits(&s, &s.w, 1).await;
    assert_eq!(node.door().unwrap().waits[0].id, wait);
    end(&s, &wait).await;
    let notes = body_of(&s, &s.w, "You stopped").await;
    assert_eq!(notes.len(), 1);
    assert_eq!(
        notes[0]["body"],
        "You stopped the wait on beta. Go on without it."
    );
    assert!(node_of(&s, &s.w).await.door().unwrap().waits.is_empty());
}

#[tokio::test]
async fn aw3_the_note_goes_to_the_inbox_not_the_terminal() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    end(&s, &wait).await;
    tokio::time::timeout(BOUND, async {
        loop {
            let notes = body_of(&s, &s.w, "You stopped").await;
            if notes.iter().all(|m| m["status"] == "delivered") && !notes.is_empty() {
                return;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the note was taken up");
    let log = std::fs::read_to_string(s.dir.path().join("prompts.jsonl")).unwrap();
    let lines: Vec<Value> = log
        .lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap())
        .filter(|line| line["prompt"].as_str().unwrap().starts_with("You stopped"))
        .collect();
    assert_eq!(lines.len(), 1, "{log}");
    assert!(lines[0]["inbox"].is_string(), "{log}");
}

#[tokio::test]
async fn aw4_an_agent_ending_its_own_wait_gets_no_note() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    let own = s
        .as_w
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap();
    assert_eq!(own["already_ended"], false);
    assert!(body_of(&s, &s.w, "You stopped").await.is_empty());
    wait_for_waits(&s, &s.w, 0).await;
}

#[tokio::test]
async fn aw4_an_agent_ending_another_agents_wait_is_forbidden() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    let other = s.as_agent(&s.b).await;
    let err = other
        .request("agent.wait_end", json!({ "id": s.w, "wait": wait }))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::FORBIDDEN);
    assert_eq!(node_of(&s, &s.w).await.door().unwrap().waits.len(), 1);
    assert!(body_of(&s, &s.w, "You stopped").await.is_empty());
    let err = s
        .user
        .request("agent.wait_end", json!({ "id": "nobody", "wait": wait }))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
    let err = s
        .user
        .request("agent.wait_end", json!({ "id": s.w, "wait": "999999" }))
        .await
        .unwrap_err();
    assert_eq!(err.code, code::NOT_FOUND);
}

#[tokio::test]
async fn aw5_ending_a_wait_twice_writes_nothing_the_second_time() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    assert_eq!(end(&s, &wait).await["already_ended"], false);
    assert_eq!(stop_notes(&s).await, 1);
    assert_eq!(end(&s, &wait).await["already_ended"], true);
    assert_eq!(stop_notes(&s).await, 1);
}

#[tokio::test]
async fn aw5_a_wake_that_fired_just_before_leaves_only_its_wake_note() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    drive(&s.user, &s.a, "Stop").await;
    tokio::time::timeout(BOUND, async {
        while body_of(&s, &s.w, "[wake]").await.is_empty() {
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the wake fired");
    let ended = end(&s, &wait).await;
    assert_eq!(ended["already_ended"], true);
    assert_eq!(body_of(&s, &s.w, "[wake]").await.len(), 1);
    assert!(body_of(&s, &s.w, "You stopped").await.is_empty());
}

#[tokio::test]
async fn aw6_a_shell_a_background_agent_and_a_todo_blocker_are_refused_with_the_reason() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    for (id, owner) in [
        ("shell:0", "shell"),
        ("background_agents", "started them"),
        ("todo:3", "blocker list"),
    ] {
        let err = s
            .user
            .request("agent.wait_end", json!({ "id": s.w, "wait": id }))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS, "{id}");
        assert!(err.message.contains(owner), "{id}: {}", err.message);
    }
    let node = node_of(&s, &s.w).await;
    assert_eq!(node.door().unwrap().waits[0].id, wait);
    assert_eq!(stop_notes(&s).await, 0);
}

#[tokio::test]
async fn aw6_an_ended_ask_no_longer_blocks_and_a_late_answer_arrives() {
    let s = Scene::start(1_000).await;
    let wait = ask_question(&s, "beta").await;
    until_kind(&s, &s.w, contracts::Kind::Blocked).await;
    end(&s, &wait).await;
    until_kind(&s, &s.w, contracts::Kind::Idle).await;
    assert!(node_of(&s, &s.w).await.door().unwrap().waits.is_empty());
    let as_b = s.as_agent(&s.b).await;
    let answer = as_b
        .request(
            "message.send",
            json!({ "to": "waiter", "kind": "note", "body": "the second one" }),
        )
        .await
        .unwrap();
    let late = body_of(&s, &s.w, "the second one").await;
    assert_eq!(late.len(), 1);
    assert_eq!(late[0]["id"], answer["id"]);
    until_kind(&s, &s.w, contracts::Kind::Idle).await;
}

#[tokio::test]
async fn aw7_a_wait_id_sent_as_a_whole_number_ends_the_wait() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    let number: i64 = wait.trim_start_matches("wake:").parse().unwrap();
    let ended = s
        .user
        .request("agent.wait_end", json!({ "id": s.w, "wait": number }))
        .await
        .unwrap();
    assert_eq!(ended["already_ended"], false);
    assert_eq!(ended["wait"], wait);
    assert_eq!(stop_notes(&s).await, 1);
    assert_eq!(end(&s, &wait).await["already_ended"], true);
    assert_eq!(stop_notes(&s).await, 1);
}

#[tokio::test]
async fn aw7_a_wait_id_that_is_not_a_whole_number_is_refused_naming_the_value() {
    let s = Scene::start(1_000).await;
    let wait = ask_wake(&s).await;
    wait_for_waits(&s, &s.w, 1).await;
    for sent in [json!(1.5), json!(-3), json!(""), json!("x")] {
        let err = s
            .user
            .request("agent.wait_end", json!({ "id": s.w, "wait": sent }))
            .await
            .unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(
            err.message.contains("wait") && err.message.contains(&sent.to_string()),
            "{}",
            err.message
        );
    }
    assert_eq!(node_of(&s, &s.w).await.door().unwrap().waits.len(), 1);
    assert_eq!(stop_notes(&s).await, 0);
    assert_eq!(end(&s, &wait).await["already_ended"], false);
}
