use std::path::Path;
use std::time::Duration;

use contracts::extension::TodoEvent;
use contracts::extension::{ApproveParams, Capability};
use contracts::{Actor, ActorKind};
use serde_json::{Value, json};
use todos::Notice;

use super::{Fx, extensions, with};

mod ow1;
use crate::auto_tests::running_daemon;

const HUM: &str = r#"import { appendFileSync } from "node:fs";
export function register(on) {
  on("action", { name: "user.hum", label: "Hum" }, async () => ({}));
  on("action", { name: "user.quit", label: "Die" }, async () => process.exit(0));
  let asked = false;
  on("agent", async ($, frame) => {
    appendFileSync(new URL("frames.log", import.meta.url), JSON.stringify(frame) + "\n");
  });
  on("todo", async ($, frame) => {
    appendFileSync(new URL("frames.log", import.meta.url), JSON.stringify(frame) + "\n");
    if (frame.event === "owned" && !asked) {
      asked = true;
      await $.todos.ask({ id: frame.id, text: "go?" });
    }
  });
}
"#;

const HUM_ANSWERS: &str = r#"import { appendFileSync } from "node:fs";
export function register(on) {
  on("action", { name: "user.hum", label: "Hum" }, async () => ({}));
  on("todo", async ($, frame) => {
    if (frame.event !== "owned") return;
    const log = (line) => appendFileSync(new URL("answers.log", import.meta.url), line + "\n");
    await $.todos.answer({ id: frame.id, text: "early" }).then(() => log("early ok"), (e) => log("early " + e.message));
    await $.todos.ask({ id: frame.id, text: "go?" });
    await $.todos.answer({ id: frame.id, text: "late" }).then(() => log("late ok"), (e) => log("late " + e.message));
  });
}
"#;

fn hum_with(root: &Path, uses: &[&str], module: &str) {
    let dir = extensions(root).join("hum");
    std::fs::create_dir_all(&dir).unwrap();
    let manifest = json!({"name": "hum", "module": "index.mjs", "permissions": ["store", "todos"], "uses": uses});
    std::fs::write(dir.join("rup-extension.json"), manifest.to_string()).unwrap();
    std::fs::write(dir.join("index.mjs"), module).unwrap();
}

fn hum(root: &Path, uses: &[&str]) {
    hum_with(root, uses, HUM);
}

impl Fx {
    async fn hum_owns_todos(&self) {
        self.hum_runs(vec![Capability::Service, Capability::TodosOwn])
            .await;
    }

    async fn hum_runs(&self, uses: Vec<Capability>) {
        let owns = uses.contains(&Capability::TodosOwn);
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        let mut user = self.user().await;
        while user.call("action.userList", Value::Null).await["result"]
            .as_array()
            .is_some_and(Vec::is_empty)
        {
            tick.tick().await;
        }
        let approve = ApproveParams {
            dir: "hum".into(),
            name: "hum".into(),
            uses,
        };
        for _ in 0..200 {
            if self.daemon.extensions.approve(approve.clone()).is_ok() {
                break;
            }
            tick.tick().await;
        }
        for _ in 0..200 {
            if (!owns || self.daemon.extensions.may_own_todos("ext:hum"))
                && self.daemon.extensions.is_live("ext:hum")
            {
                return;
            }
            tick.tick().await;
        }
        panic!("hum never ran with its approved uses");
    }

    async fn frames(&self, count: usize) -> Vec<Value> {
        self.frames_in(count, 40).await
    }

    async fn sends_fewer_than(&self, count: usize) -> bool {
        self.frames_in(count, 10).await.is_empty()
    }

    async fn frames_in(&self, count: usize, ticks: usize) -> Vec<Value> {
        let file = extensions(self.root.path()).join("hum/frames.log");
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..ticks {
            let frames: Vec<Value> = std::fs::read_to_string(&file)
                .unwrap_or_default()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            if frames.len() >= count {
                return frames;
            }
            tick.tick().await;
        }
        Vec::new()
    }
}

#[tokio::test]
async fn hu4_the_todo_frame_says_owned_taken_lapsed_and_answered() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut user = fx.user().await;
    let hum = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    let id = user.call("todo.create", json!({"title": "t"})).await["result"]["id"].clone();
    user.call("todo.assign", json!({"id": id, "owner": hum}))
        .await;
    let frames = fx.frames(1).await;
    assert_eq!(frames[0]["event"], "owned");
    assert_eq!(frames[0]["id"], id);

    let mut answered = Value::Null;
    for _ in 0..100 {
        answered = user
            .call("todo.answer", json!({"id": id, "text": "yes"}))
            .await;
        if answered["error"].is_null() {
            break;
        }
        tick.tick().await;
    }
    assert!(answered["error"].is_null(), "{answered}");
    let frames = fx.frames(2).await;
    assert_eq!(frames[1]["event"], "answered");
    assert_eq!(frames[1]["answer"], "yes");
    let hold = frames[1]["hold"].clone();

    user.call("todo.assign", json!({"id": id, "owner": null}))
        .await;
    let frames = fx.frames(3).await;
    assert_eq!(frames[2]["event"], "taken");
    assert_eq!(frames[2]["hold"], hold);

    user.call("todo.assign", json!({"id": id, "owner": hum}))
        .await;
    assert_eq!(fx.frames(4).await[3]["event"], "owned");
    let no_restart = fx.daemon.extensions.scanning.lock().await;
    user.call("action.run", json!({"name": "user.quit"})).await;
    for _ in 0..200 {
        if !fx.daemon.extensions.is_live("ext:hum") {
            break;
        }
        tick.tick().await;
    }
    fx.daemon
        .extensions
        .tick_leases(&fx.daemon, Duration::from_secs(11 * 60))
        .await;
    drop(no_restart);
    fx.hum_owns_todos().await;
    let frames = fx.frames(5).await;
    assert_eq!(frames[4]["event"], "lapsed");
    assert_eq!(frames[4]["id"], id);
}

#[tokio::test]
async fn hu102_an_extension_answers_only_the_question_it_asked() {
    let fx = with(|root| hum_with(root, &["service", "todos.own"], HUM_ANSWERS)).await;
    fx.hum_owns_todos().await;
    let mut user = fx.user().await;
    let hum = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    let id = user.call("todo.create", json!({"title": "t"})).await["result"]["id"].clone();
    user.call("todo.assign", json!({"id": id, "owner": hum}))
        .await;
    let file = extensions(fx.root.path()).join("hum/answers.log");
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    let mut lines = Vec::new();
    for _ in 0..100 {
        lines = std::fs::read_to_string(&file)
            .unwrap_or_default()
            .lines()
            .map(str::to_owned)
            .collect();
        if lines.len() >= 2 {
            break;
        }
        tick.tick().await;
    }
    assert!(
        lines[0].starts_with("early ") && lines[0] != "early ok",
        "{lines:?}"
    );
    assert_eq!(lines[1], "late ok", "{lines:?}");
}

#[tokio::test]
async fn hu4_an_extension_without_todos_own_hears_nothing() {
    let fx = with(|root| hum(root, &[])).await;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        if fx.daemon.extensions.is_live("ext:hum") {
            break;
        }
        tick.tick().await;
    }
    let mut user = fx.user().await;
    let hum = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    let id = user.call("todo.create", json!({"title": "t"})).await["result"]["id"].clone();
    let refused = user
        .call("todo.assign", json!({"id": id, "owner": hum}))
        .await;
    assert!(refused["error"].is_object());
    assert!(fx.sends_fewer_than(1).await);
}

#[tokio::test]
async fn hu4_taken_and_lapsed_end_only_the_holders_agents_for_that_todo() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = running_daemon(dir.path());
    let hum = Actor {
        kind: ActorKind::Ext,
        id: "ext:hum".into(),
        parent: None,
    };
    let started = [
        (1, "hum", "a"),
        (2, "hum", "b"),
        (3, "hum", "c"),
        (4, "hum", "d"),
        (1, "other", "e"),
    ];
    daemon
        .extensions
        .todo_agents
        .lock()
        .extend(started.map(|(todo, folder, agent)| (todo, folder.to_owned(), agent.to_owned())));
    for (todo, event) in [
        (1, TodoEvent::Taken),
        (2, TodoEvent::Lapsed),
        (3, TodoEvent::Answered),
    ] {
        let notice = Notice {
            holder: hum.clone(),
            todo,
            hold: 1,
            event,
            answer: None,
            ready: None,
            pr: None,
        };
        daemon.extensions.tell(&daemon, notice).await;
    }
    let kept: Vec<_> = daemon
        .extensions
        .todo_agents
        .lock()
        .iter()
        .map(|(_, _, agent)| agent.clone())
        .collect();
    assert_eq!(kept, ["c", "d", "e"]);
}

fn ended(agent: &str, kind: &str) -> contracts::EventData {
    let status = serde_json::from_value(json!({"id": agent, "attempt": "1", "status_revision": "1", "ended": true, "status": {"kind": kind, "label": "", "since": 0, "finished": "0"}})).unwrap();
    contracts::EventData::AgentStatus(Box::new(status))
}

#[tokio::test]
async fn hu4b_the_agent_frame_says_ended_with_the_result() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    for agent in ["a", "b"] {
        fx.daemon
            .extensions
            .heard_agents
            .lock()
            .insert(agent.into(), "hum".into());
    }
    fx.daemon.bus.emit(Actor::daemon(), ended("a", "done"));
    fx.daemon.bus.emit(Actor::daemon(), ended("a", "done"));
    fx.daemon.bus.emit(Actor::daemon(), ended("b", "error"));
    let frames = fx.frames(2).await;
    assert_eq!(
        frames,
        [
            json!({"t": "agent", "event": "ended", "agent": "a", "result": "done"}),
            json!({"t": "agent", "event": "ended", "agent": "b", "result": "error"}),
        ]
    );
    assert!(fx.sends_fewer_than(3).await, "a repeat end says nothing");
}

#[tokio::test]
async fn hu70_an_ended_frame_waits_for_a_restarted_extension() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    fx.daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    let mut user = fx.user().await;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    user.call("action.run", json!({"name": "user.quit"})).await;
    for _ in 0..200 {
        if !fx.daemon.extensions.is_live("ext:hum") {
            break;
        }
        tick.tick().await;
    }
    fx.daemon.bus.emit(Actor::daemon(), ended("a", "done"));
    fx.daemon.bus.emit(Actor::daemon(), ended("a", "done"));
    fx.hum_owns_todos().await;
    assert_eq!(
        fx.frames(1).await,
        [json!({"t": "agent", "event": "ended", "agent": "a", "result": "done"})]
    );
    assert!(fx.sends_fewer_than(2).await, "it is told once");
}

#[tokio::test]
async fn hu4b_only_the_starting_extension_hears_its_agents_end() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    fx.daemon
        .bus
        .emit(Actor::daemon(), ended("stranger", "done"));
    assert!(fx.sends_fewer_than(1).await);

    let without = with(|root| hum(root, &["service"])).await;
    without.hum_runs(vec![Capability::Service]).await;
    without
        .daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    without.daemon.bus.emit(Actor::daemon(), ended("a", "done"));
    assert!(without.sends_fewer_than(1).await);
}

#[tokio::test]
async fn hu68_the_unblocked_frame_reaches_the_owning_extension() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    let mut user = fx.user().await;
    let hum = json!({"kind": "ext", "id": "ext:hum", "parent": null});
    let mut make = async |title: &str| {
        user.call("todo.create", json!({"title": title})).await["result"]["id"].clone()
    };
    let (spent, blocker, part) = (
        make("spent").await,
        make("blocker").await,
        make("part").await,
    );
    user.call("todo.assign", json!({"id": spent, "owner": hum}))
        .await;
    fx.frames(1).await;
    user.call(
        "todo.setBlockers",
        json!({"id": part, "blockers": [blocker]}),
    )
    .await;
    user.call("todo.assign", json!({"id": part, "owner": hum}))
        .await;
    assert_eq!(fx.frames(2).await[1]["event"], "owned");

    user.call("todo.complete", json!({"id": blocker})).await;
    let frames = fx.frames(3).await;
    assert_eq!(frames[2]["event"], "unblocked");
    assert_eq!(frames[2]["id"], part);
}

fn status(agent: &str, kind: &str) -> contracts::EventData {
    labeled(agent, kind, "")
}

fn labeled(agent: &str, kind: &str, label: &str) -> contracts::EventData {
    let status = serde_json::from_value(json!({"id": agent, "attempt": "1", "status_revision": "1", "status": {"kind": kind, "label": label, "since": 0, "finished": "0"}})).unwrap();
    contracts::EventData::AgentStatus(Box::new(status))
}

impl Fx {
    async fn hum_approved(
        &self,
        uses: &[Capability],
    ) -> contracts::extension::ExtensionCapabilities {
        self.daemon
            .extensions
            .approvals
            .record("hum", "hum", uses)
            .unwrap();
        let mut tick = tokio::time::interval(Duration::from_millis(50));
        for _ in 0..200 {
            let listed = self.daemon.extensions.capabilities();
            if let Some(row) = listed.into_iter().find(|row| row.dir == "hum")
                && row.granted.contains(&Capability::TodosOwn)
                && self.daemon.extensions.is_live("ext:hum")
            {
                return row;
            }
            tick.tick().await;
        }
        panic!("hum never ran with its approved grants");
    }
}

#[tokio::test]
async fn hu85_an_added_capability_keeps_the_approved_ones() {
    let fx = with(|root| hum(root, &["service", "todos.own", "panel", "agents.place"])).await;
    let row = fx
        .hum_approved(&[Capability::Service, Capability::TodosOwn])
        .await;
    assert_eq!(row.granted, [Capability::Service, Capability::TodosOwn]);
    assert_eq!(row.waiting, [Capability::Panel, Capability::AgentsPlace]);
}

#[tokio::test]
async fn hu85_the_kept_todos_own_grant_still_sends_frames() {
    let fx = with(|root| hum(root, &["service", "todos.own", "panel"])).await;
    fx.hum_approved(&[Capability::Service, Capability::TodosOwn])
        .await;
    fx.daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    fx.daemon.bus.emit(Actor::daemon(), ended("a", "done"));
    assert_eq!(fx.frames(1).await[0]["event"], "ended");
}

#[tokio::test]
async fn hu85_allowing_the_added_set_grants_the_panel() {
    let fx = with(|root| hum(root, &["service", "todos.own", "panel"])).await;
    fx.hum_approved(&[Capability::Service, Capability::TodosOwn])
        .await;
    fx.daemon
        .extensions
        .approve(ApproveParams {
            dir: "hum".into(),
            name: "hum".into(),
            uses: vec![Capability::Panel],
        })
        .unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        let listed = fx.daemon.extensions.capabilities();
        if listed[0].granted.contains(&Capability::Panel) {
            assert!(listed[0].waiting.is_empty());
            return;
        }
        tick.tick().await;
    }
    panic!("panel never granted");
}

#[tokio::test]
async fn hu85_a_changed_name_keeps_no_grant() {
    let fx = with(|root| hum(root, &["service", "todos.own", "panel"])).await;
    fx.daemon
        .extensions
        .approvals
        .record("hum", "other", &[Capability::TodosOwn])
        .unwrap();
    fx.daemon
        .extensions
        .approvals
        .record("elsewhere", "hum", &[Capability::TodosOwn])
        .unwrap();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    for _ in 0..200 {
        if let Some(row) = fx.daemon.extensions.capabilities().first() {
            assert_eq!(row.granted, [Capability::Service]);
            return;
        }
        tick.tick().await;
    }
    panic!("hum never loaded");
}

#[tokio::test]
async fn hu85_a_dropped_capability_is_not_granted() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    let row = fx
        .hum_approved(&[Capability::Service, Capability::TodosOwn, Capability::Panel])
        .await;
    assert_eq!(row.granted, [Capability::Service, Capability::TodosOwn]);
}

#[tokio::test]
async fn hu86_an_idle_step_agent_sends_one_idle_frame() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    fx.daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    fx.daemon.bus.emit(Actor::daemon(), status("a", "idle"));
    fx.daemon.bus.emit(Actor::daemon(), status("a", "idle"));
    assert_eq!(
        fx.frames(1).await,
        [json!({"t": "agent", "event": "idle", "agent": "a", "result": "done"})]
    );
    fx.daemon.bus.emit(Actor::daemon(), status("a", "working"));
    fx.daemon.bus.emit(Actor::daemon(), status("a", "idle"));
    assert_eq!(
        fx.frames(2).await.len(),
        2,
        "a new turn end says idle again"
    );
    assert!(fx.sends_fewer_than(3).await, "no third frame");

    let without = with(|root| hum(root, &[])).await;
    without
        .daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    without
        .daemon
        .bus
        .emit(Actor::daemon(), status("a", "idle"));
    assert!(without.sends_fewer_than(1).await);
}

#[tokio::test]
async fn hu140_quiet_sends_the_cause() {
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    fx.daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    fx.daemon
        .bus
        .emit(Actor::daemon(), labeled("a", "working", agents::STALLED));
    fx.daemon
        .bus
        .emit(Actor::daemon(), labeled("a", "working", agents::STALLED));
    assert_eq!(
        fx.frames(1).await,
        [
            json!({"t": "agent", "event": "stalled", "agent": "a", "result": "done", "cause": "quiet"})
        ]
    );
    fx.daemon.bus.emit(Actor::daemon(), status("a", "working"));
    fx.daemon
        .bus
        .emit(Actor::daemon(), labeled("a", "working", agents::STALLED));
    assert_eq!(fx.frames(2).await.len(), 2, "a signal ends the stall");
    assert!(fx.sends_fewer_than(3).await, "no third frame");
}

#[tokio::test]
async fn hu140_asking_at_startup_sends_the_cause() {
    use contracts::extension::StallCause;
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    fx.daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    fx.daemon
        .extensions
        .tell_stalled("a", StallCause::AskingAtStartup)
        .await;
    assert_eq!(
        fx.frames(1).await,
        [
            json!({"t": "agent", "event": "stalled", "agent": "a", "result": "done", "cause": "asking-at-startup"})
        ]
    );
}

#[tokio::test]
async fn hu140_a_stall_frame_goes_only_to_an_extension_that_owns_todos() {
    let without = with(|root| hum(root, &[])).await;
    without
        .daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    without
        .daemon
        .bus
        .emit(Actor::daemon(), labeled("a", "working", agents::STALLED));
    assert!(without.sends_fewer_than(1).await);
}

#[tokio::test]
async fn hu140_never_started_sends_the_stall_frame_and_no_idle() {
    use contracts::extension::StallCause;
    let fx = with(|root| hum(root, &["service", "todos.own"])).await;
    fx.hum_owns_todos().await;
    fx.daemon
        .extensions
        .heard_agents
        .lock()
        .insert("a".into(), "hum".into());
    fx.daemon
        .extensions
        .tell_stalled("a", StallCause::NeverStarted)
        .await;
    fx.daemon.bus.emit(Actor::daemon(), status("a", "idle"));
    assert_eq!(
        fx.frames(1).await,
        [
            json!({"t": "agent", "event": "stalled", "agent": "a", "result": "done", "cause": "never-started"})
        ]
    );
    assert!(fx.sends_fewer_than(2).await, "no idle in its place");
    fx.daemon.bus.emit(Actor::daemon(), status("a", "working"));
    fx.daemon.bus.emit(Actor::daemon(), status("a", "idle"));
    let frames = fx.frames(2).await;
    assert_eq!(
        frames[1]["event"], "idle",
        "an Agent that starts late sends idle"
    );
}
