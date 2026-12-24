use std::time::Duration;

use contracts::ActorKind;
use contracts::agent::RailNode;
use rpc::code;
use serde_json::{Value, json};

use super::daemon::{Project, needs_you, poll_until, rail_tree, signal, start};
use super::{actor, agent_in_as, client_as, start_door};

pub(super) const STOP: &str = "Stop";
pub(super) const WORK: &str = "UserPromptSubmit";
pub(super) const FAIL: &str = "StopFailure";

pub(super) async fn drive(user: &rpc::Client, id: &str, event: &str) {
    signal(user, id, json!({ "hook_event_name": event })).await;
}

pub(super) async fn ask(
    who: &rpc::Client,
    ids: &[&str],
    any: bool,
) -> Result<Value, rpc::RpcError> {
    who.request("agent.wake", json!({ "ids": ids, "any": any }))
        .await
}

pub(super) async fn messages(user: &rpc::Client, to: &str, prefix: &str) -> Vec<Value> {
    let listed = user
        .request("message.list", json!({ "to": to }))
        .await
        .unwrap();
    listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["body"].as_str().unwrap().starts_with(prefix))
        .cloned()
        .collect()
}

pub(super) async fn notes(user: &rpc::Client, to: &str, prefix: &str, least: usize) -> Vec<Value> {
    poll_until("the notes", async || {
        let found = messages(user, to, prefix).await;
        (found.len() >= least).then_some(found)
    })
    .await
}

pub(super) async fn still(user: &rpc::Client, to: &str, prefix: &str, count: usize) {
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert_eq!(messages(user, to, prefix).await.len(), count);
}

async fn name_of(user: &rpc::Client, id: &str) -> String {
    rail_tree(user)
        .await
        .into_iter()
        .find(|node| node.base.id == id)
        .unwrap()
        .base
        .name
}

pub(super) async fn named(
    project: &Project,
    user: &rpc::Client,
    name: &str,
    parent: Option<&str>,
) -> String {
    let node = user
        .request(
            "agent.spawn",
            json!({ "cwd": project.dir.path(), "prompt": null, "parent": parent, "name": name }),
        )
        .await
        .unwrap();
    serde_json::from_value::<RailNode>(node).unwrap().base.id
}

pub(super) struct Scene {
    pub(super) project: Project,
    pub(super) user: rpc::Client,
    pub(super) door: String,
    pub(super) a: String,
    pub(super) b: String,
    pub(super) w: String,
    pub(super) as_w: rpc::Client,
}

pub(super) async fn scene(fake: &[(&str, &str)]) -> Scene {
    let project = start(fake);
    let user = project.client().await;
    let door = start_door(&user).await;
    let a = named(&project, &user, "alpha", Some(&door)).await;
    let b = named(&project, &user, "beta", Some(&door)).await;
    let w = user
        .request(
            "agent.spawn",
            json!({"cwd":project.dir.path(), "name":"waiter", "prompt":"Wait for updates"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    for id in [&a, &b] {
        drive(&user, id, WORK).await;
    }
    let as_w = client_as(&project, actor(ActorKind::Agent, &w)).await;
    Scene {
        project,
        user,
        door,
        a,
        b,
        w,
        as_w,
    }
}

#[tokio::test]
async fn b41_a_request_returns_at_once_and_holds_nothing_open() {
    let s = scene(&[]).await;
    let reply = tokio::time::timeout(Duration::from_secs(5), ask(&s.as_w, &[&s.a, &s.b], false))
        .await
        .expect("the call returned while both children work")
        .unwrap();
    assert_eq!(reply["fired"], false);
    assert!(reply["id"].as_u64().is_some());
    still(&s.user, &s.w, "[wake]", 0).await;
}

#[tokio::test]
async fn b41_an_already_finished_agent_fires_at_once() {
    let s = scene(&[]).await;
    drive(&s.user, &s.a, STOP).await;
    let reply = ask(&s.as_w, &[&s.a], false).await.unwrap();
    assert_eq!(reply["fired"], true);
    assert_eq!(notes(&s.user, &s.w, "[wake]", 1).await.len(), 1);
}

#[tokio::test]
async fn dcl3_a_stop_over_background_work_holds_agent_wake_until_it_ends() {
    let s = scene(&[]).await;
    let start = json!({"hook_event_name": "SubagentStart", "agent_id": "C"});
    signal(&s.user, &s.a, start).await;
    drive(&s.user, &s.a, STOP).await;
    let reply = ask(&s.as_w, &[&s.a], false).await.unwrap();
    assert_eq!(reply["fired"], false, "background work holds the request");
    still(&s.user, &s.w, "[wake]", 0).await;
    let stop = json!({"hook_event_name": "SubagentStop", "agent_id": "C"});
    signal(&s.user, &s.a, stop).await;
    assert_eq!(notes(&s.user, &s.w, "[wake]", 1).await.len(), 1);
    still(&s.user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b41_all_waits_for_every_named_agent_and_keeps_a_flip_finished() {
    let s = scene(&[]).await;
    ask(&s.as_w, &[&s.a, &s.b], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    drive(&s.user, &s.a, WORK).await;
    still(&s.user, &s.w, "[wake]", 0).await;
    drive(&s.user, &s.b, STOP).await;
    let note = notes(&s.user, &s.w, "[wake]", 1).await;
    let body = note[0]["body"].as_str().unwrap();
    let (a, b) = (name_of(&s.user, &s.a).await, name_of(&s.user, &s.b).await);
    assert!(
        body.contains(&format!("{a} is working")) && body.contains(&format!("{b} is idle")),
        "{body}"
    );
}

#[tokio::test]
async fn b41_any_fires_on_the_first() {
    let s = scene(&[]).await;
    ask(&s.as_w, &[&s.a, &s.b], true).await.unwrap();
    still(&s.user, &s.w, "[wake]", 0).await;
    drive(&s.user, &s.b, STOP).await;
    let note = notes(&s.user, &s.w, "[wake]", 1).await;
    let body = note[0]["body"].as_str().unwrap();
    let a = name_of(&s.user, &s.a).await;
    assert!(body.contains(&format!("{a} is working")), "{body}");
}

#[tokio::test]
async fn b41_a_removed_agent_counts_as_done() {
    let s = scene(&[]).await;
    ask(&s.as_w, &[&s.a, &s.b], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    s.user
        .request("rail.remove", json!({ "id": s.b }))
        .await
        .unwrap();
    let note = notes(&s.user, &s.w, "[wake]", 1).await;
    assert!(
        {
            let body = note[0]["body"].as_str().unwrap();
            body.contains("beta is done") || body.contains("an Agent that is gone is done")
        },
        "{note:?}"
    );
}

#[tokio::test]
async fn e2704a_wake_and_attention_notes_use_names() {
    let s = scene(&[]).await;
    s.user
        .request("rail.rename", json!({"id":s.a,"name":"renamed-child"}))
        .await
        .unwrap();
    ask(&s.as_w, &[&s.a], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    let wake = notes(&s.user, &s.w, "[wake]", 1).await;
    let body = wake[0]["body"].as_str().unwrap();
    assert!(body.contains("renamed-child is idle"), "{body}");
    assert!(!body.contains(&format!("{} is idle", s.a)), "{body}");
    let child = agent_in_as(&s.project, &s.w).await;
    s.user
        .request("rail.rename", json!({"id":child,"name":"attention-child"}))
        .await
        .unwrap();
    drive(&s.user, &child, WORK).await;
    drive(&s.user, &child, FAIL).await;
    poll_until("named attention note", async || {
        let notes = messages(&s.user, &s.w, "[digest]").await;
        notes
            .iter()
            .any(|note| {
                note["body"]
                    .as_str()
                    .unwrap()
                    .contains("attention-child is error")
            })
            .then_some(())
    })
    .await;
}

#[tokio::test]
async fn b41_refusals_save_nothing() {
    let s = scene(&[]).await;
    let code_of = |result: Result<Value, rpc::RpcError>| result.unwrap_err().code;
    let ids: Vec<String> = (0..21).map(|n| format!("x{n}")).collect();
    let ids: Vec<&str> = ids.iter().map(String::as_str).collect();
    assert_eq!(code_of(ask(&s.user, &[&s.a], false).await), code::FORBIDDEN);
    assert_eq!(
        code_of(ask(&s.as_w, &["no-such"], false).await),
        code::NOT_FOUND
    );
    for refused in [
        vec![],
        vec![s.w.as_str()],
        vec![s.a.as_str(), s.a.as_str()],
        ids,
    ] {
        assert_eq!(
            code_of(ask(&s.as_w, &refused, false).await),
            code::INVALID_PARAMS,
            "{refused:?}"
        );
    }
    let c = named(&s.project, &s.user, "gamma", Some(&s.door)).await;
    let d = named(&s.project, &s.user, "delta", Some(&s.door)).await;
    drive(&s.user, &c, WORK).await;
    drive(&s.user, &d, WORK).await;
    let lists: [Vec<&str>; 9] = [
        vec![&s.a],
        vec![&s.b],
        vec![&c],
        vec![&d],
        vec![&s.a, &s.b],
        vec![&s.a, &c],
        vec![&s.a, &d],
        vec![&s.b, &c],
        vec![&s.b, &d],
    ];
    for list in &lists[..8] {
        ask(&s.as_w, list, false).await.unwrap();
    }
    assert_eq!(
        code_of(ask(&s.as_w, &lists[8], false).await),
        code::CONFLICT
    );
}

#[tokio::test]
async fn b41_no_timer_is_set() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(clock.path(), "0").unwrap();
    let s = scene(&[("RUPD_MESSAGES_CLOCK", clock.path().to_str().unwrap())]).await;
    let before = rail_tree(&s.user).await;
    std::fs::write(clock.path(), (24 * 3600 * 1000).to_string()).unwrap();
    s.user
        .request("todo.create", json!({ "title": "wakes the Daemon up" }))
        .await
        .unwrap();
    still(&s.user, &s.w, "[wake]", 0).await;
    let after = rail_tree(&s.user).await;
    let kinds = |nodes: &[RailNode]| -> Vec<String> {
        nodes
            .iter()
            .map(|n| format!("{} {:?}", n.id, n.status().map(|s| s.kind)))
            .collect()
    };
    assert_eq!(kinds(&before), kinds(&after));
}

#[tokio::test]
async fn b41_a_request_ends_with_its_agent() {
    let s = scene(&[]).await;
    ask(&s.as_w, &[&s.a], false).await.unwrap();
    s.user
        .request("rail.remove", json!({ "id": s.w }))
        .await
        .unwrap();
    drive(&s.user, &s.a, STOP).await;
    still(&s.user, &s.w, "[wake]", 0).await;
    let all = s.user.request("message.list", json!({})).await.unwrap();
    assert!(
        all.as_array()
            .unwrap()
            .iter()
            .all(|m| !m["body"].as_str().unwrap().starts_with("[wake]")),
        "{all}"
    );
}

#[tokio::test]
async fn b42_a_firing_creates_one_note_with_each_agents_kind_and_last() {
    let s = scene(&[]).await;
    ask(&s.as_w, &[&s.b, &s.a], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    drive(&s.user, &s.b, WORK).await;
    drive(&s.user, &s.b, FAIL).await;
    let note = &notes(&s.user, &s.w, "[wake]", 1).await[0];
    assert_eq!(note["kind"], "note");
    assert_eq!(note["from"]["id"], "rupd");
    let body = note["body"].as_str().unwrap();
    let (a, b) = (name_of(&s.user, &s.a).await, name_of(&s.user, &s.b).await);
    let at = |name: &str| body.find(&format!("{name} is ")).unwrap();
    assert!(at(&b) < at(&a), "in the order named: {body}");
    assert!(body.contains(&format!("{b} is error\n  last: ")), "{body}");
    assert!(body.lines().all(|line| line.len() <= 512));
}

#[tokio::test]
async fn b42_a_fired_request_never_fires_again() {
    let s = scene(&[]).await;
    ask(&s.as_w, &[&s.a, &s.b], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    drive(&s.user, &s.b, STOP).await;
    notes(&s.user, &s.w, "[wake]", 1).await;
    for id in [&s.a, &s.b] {
        drive(&s.user, id, WORK).await;
        drive(&s.user, id, STOP).await;
    }
    still(&s.user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b42_the_note_and_the_removal_are_one_write() {
    let fault = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(fault.path(), "wake").unwrap();
    let s = scene(&[("RUPD_MESSAGES_FAULT_FILE", fault.path().to_str().unwrap())]).await;
    ask(&s.as_w, &[&s.a], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    still(&s.user, &s.w, "[wake]", 0).await;
    std::fs::write(fault.path(), "").unwrap();
    drive(&s.user, &s.a, WORK).await;
    drive(&s.user, &s.a, STOP).await;
    notes(&s.user, &s.w, "[wake]", 1).await;
    still(&s.user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b42_a_flood_of_firings_is_not_capped_by_b22() {
    let s = scene(&[]).await;
    drive(&s.user, &s.a, STOP).await;
    for _ in 0..10 {
        assert_eq!(ask(&s.as_w, &[&s.a], false).await.unwrap()["fired"], true);
    }
    assert_eq!(notes(&s.user, &s.w, "[wake]", 10).await.len(), 10);
}

#[tokio::test]
async fn b43_error_and_needs_you_reach_a_non_door_parent() {
    let s = scene(&[]).await;
    let c = agent_in_as(&s.project, &s.w).await;
    let n = name_of(&s.user, &c).await;
    drive(&s.user, &c, WORK).await;
    drive(&s.user, &c, FAIL).await;
    let note = &notes(&s.user, &s.w, "[digest]", 1).await[0];
    assert!(
        note["body"]
            .as_str()
            .unwrap()
            .contains(&format!("{n} is error")),
        "{note}"
    );
    let d = agent_in_as(&s.project, &s.w).await;
    needs_you(&s.user, &d).await;
    let n = name_of(&s.user, &d).await;
    poll_until("the needs-you note", async || {
        let found = messages(&s.user, &s.w, "[digest]").await;
        found
            .iter()
            .any(|m| {
                m["body"]
                    .as_str()
                    .unwrap()
                    .contains(&format!("{n} is needs-you"))
            })
            .then_some(())
    })
    .await;
}

#[tokio::test]
async fn b43_the_note_is_not_held_behind_an_all_request() {
    let s = scene(&[]).await;
    let c1 = agent_in_as(&s.project, &s.w).await;
    let c2 = agent_in_as(&s.project, &s.w).await;
    drive(&s.user, &c2, WORK).await;
    ask(&s.as_w, &[&c1, &c2], false).await.unwrap();
    drive(&s.user, &c1, WORK).await;
    drive(&s.user, &c1, FAIL).await;
    notes(&s.user, &s.w, "[digest]", 1).await;
    still(&s.user, &s.w, "[wake]", 0).await;
}

#[tokio::test]
async fn b43_one_note_not_two_for_a_door() {
    let s = scene(&[]).await;
    drive(&s.user, &s.a, WORK).await;
    drive(&s.user, &s.a, FAIL).await;
    let a = name_of(&s.user, &s.a).await;
    notes(&s.user, &s.door, &format!("[digest] {a} is error"), 1).await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    let pushes = messages(&s.user, &s.door, "[digest]").await;
    let errors = pushes
        .iter()
        .filter(|m| {
            m["body"]
                .as_str()
                .unwrap()
                .contains(&format!("{a} is error"))
        })
        .count();
    assert_eq!(errors, 1, "{pushes:?}");
}

#[tokio::test]
async fn b43_a_change_that_also_fires_a_wake_sends_only_the_wake_note() {
    let s = scene(&[]).await;
    let c = agent_in_as(&s.project, &s.w).await;
    drive(&s.user, &c, WORK).await;
    ask(&s.as_w, &[&c], true).await.unwrap();
    drive(&s.user, &c, WORK).await;
    drive(&s.user, &c, FAIL).await;
    notes(&s.user, &s.w, "[wake]", 1).await;
    still(&s.user, &s.w, "[digest]", 0).await;
}

#[tokio::test]
async fn b43_the_note_is_outside_b22s_caps() {
    let s = scene(&[]).await;
    let mut children = Vec::new();
    for _ in 0..10 {
        children.push(agent_in_as(&s.project, &s.w).await);
    }
    for c in &children {
        drive(&s.user, c, WORK).await;
        drive(&s.user, c, FAIL).await;
    }
    assert_eq!(notes(&s.user, &s.w, "[digest]", 10).await.len(), 10);
}

pub(super) async fn typed(log: &std::path::Path, least: usize) -> Vec<Value> {
    poll_until("the typed prompts", async || {
        let lines: Vec<Value> = std::fs::read_to_string(log)
            .unwrap_or_default()
            .lines()
            .map(|line| serde_json::from_str::<Value>(line).unwrap())
            .filter(|line| line["inbox"].is_string())
            .collect();
        (lines.len() >= least).then_some(lines)
    })
    .await
}

pub(super) const NO_CHANNEL: (&str, &str) = ("ROUNDUP_CHANNEL_DEADLINE_MS", "100");

pub(super) async fn taken(log: &std::path::Path, id: u64) -> Value {
    poll_until("the wake inbox entry", async || {
        typed(log, 1)
            .await
            .into_iter()
            .find(|entry| entry["inbox"] == format!("rup-{id}"))
    })
    .await
}

pub(super) async fn status_of(user: &rpc::Client, id: u64) -> String {
    let message = user
        .request("message.get", json!({ "id": id }))
        .await
        .unwrap();
    message["status"].as_str().unwrap().to_owned()
}

#[tokio::test]
async fn b42_the_note_goes_through_the_inbox_at_the_next_idle() {
    let logs = tempfile::tempdir().unwrap();
    let prompts = logs.path().join("prompts.jsonl");
    let s = scene(&[("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap())]).await;
    drive(&s.user, &s.a, STOP).await;
    ask(&s.as_w, &[&s.a], false).await.unwrap();
    let note = &notes(&s.user, &s.w, "[wake]", 1).await[0];
    let id = note["id"].as_u64().unwrap();
    let prompt = poll_until("the wake prompt", async || {
        typed(&prompts, 1)
            .await
            .iter()
            .find(|line| line["prompt"].as_str().unwrap().contains("[wake]"))
            .map(|line| line["prompt"].as_str().unwrap().to_owned())
    })
    .await;
    assert_eq!(prompt, note["body"].as_str().unwrap());
    poll_until("the note to be delivered", async || {
        (status_of(&s.user, id).await == "delivered").then_some(())
    })
    .await;
}

pub(super) fn project_db(project: &Project) -> rusqlite::Connection {
    rusqlite::Connection::open(project.data_dir().join("project.db")).unwrap()
}

pub(super) fn finished_event(id: &str, kind: contracts::Kind) -> String {
    serde_json::to_string(&contracts::Event {
        seq: None,
        actor: contracts::Actor::daemon(),
        data: contracts::EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
            end: None,
            ended: false,
            id: id.into(),
            attempt: contracts::agent::Ordinal::first(),
            status_revision: contracts::agent::Ordinal::parse("99").unwrap(),
            status: contracts::Status {
                kind,
                label: "finished".into(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            },
        })),
    })
    .unwrap()
}

pub(super) fn save_request(project: &Project, waiter: &str, ids: &[&str], seen: u64) {
    project_db(project)
        .execute(
            "INSERT INTO wakes (waiter, any_of, ids, finished, seen) VALUES (?1, 0, ?2, '[]', ?3)",
            rusqlite::params![waiter, json!(ids).to_string(), seen as i64],
        )
        .unwrap();
}

pub(super) fn head(project: &Project) -> u64 {
    let top: i64 = project_db(project)
        .query_row("SELECT MAX(id) FROM events", [], |row| row.get(0))
        .unwrap();
    top as u64
}

pub(super) async fn start_again(user: &rpc::Client, door: &str) {
    user.request("rail.startDoor", json!({ "id": door }))
        .await
        .unwrap();
    drive(user, door, WORK).await;
    drive(user, door, STOP).await;
}

#[tokio::test]
async fn b44_a_finish_while_the_daemon_was_down_fires_once_after_the_restart() {
    let mut s = scene(&[]).await;
    let seen = head(&s.project);
    s.project.crash();
    let db = project_db(&s.project);
    db.execute(
        "INSERT INTO events (event) VALUES (?1)",
        [finished_event(&s.a, contracts::Kind::Idle)],
    )
    .unwrap();
    save_request(&s.project, &s.door, &[&s.a], seen);
    drop(db);
    s.project.restart(&[]);
    let user = s.project.client().await;
    start_again(&user, &s.door).await;
    assert_eq!(notes(&user, &s.door, "[wake]", 1).await.len(), 1);
    s.project.restart(&[]);
    let user = s.project.client().await;
    still(&user, &s.door, "[wake]", 1).await;
}

#[tokio::test]
async fn b44_a_fired_request_does_not_fire_again_after_a_kill() {
    let mut s = scene(&[]).await;
    let as_door = client_as(&s.project, actor(ActorKind::Agent, &s.door)).await;
    ask(&as_door, &[&s.a, &s.b], false).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    drive(&s.user, &s.b, STOP).await;
    notes(&s.user, &s.door, "[wake]", 1).await;
    s.project.restart(&[]);
    let user = s.project.client().await;
    start_again(&user, &s.door).await;
    still(&user, &s.door, "[wake]", 1).await;
}

#[tokio::test]
async fn b44_a_kill_between_the_finish_and_the_decision_fires_once() {
    let mut s = scene(&[]).await;
    drive(&s.user, &s.a, STOP).await;
    let finish = head(&s.project);
    s.project.crash();
    save_request(&s.project, &s.door, &[&s.a], finish - 1);
    s.project.restart(&[]);
    let user = s.project.client().await;
    start_again(&user, &s.door).await;
    assert_eq!(notes(&user, &s.door, "[wake]", 1).await.len(), 1);
    still(&user, &s.door, "[wake]", 1).await;
}

#[tokio::test]
async fn b44_an_expired_log_falls_back_to_the_present_kinds() {
    let mut s = scene(&[]).await;
    s.project.crash();
    project_db(&s.project)
        .execute("DELETE FROM events", [])
        .unwrap();
    save_request(&s.project, &s.door, &[&s.a], 0);
    s.project.restart(&[]);
    let user = s.project.client().await;
    start_again(&user, &s.door).await;
    assert_eq!(notes(&user, &s.door, "[wake]", 1).await.len(), 1);
    still(&user, &s.door, "[wake]", 1).await;
}

#[tokio::test]
async fn b44_a_note_in_flight_at_the_kill_is_written_again_not_made_again() {
    let logs = tempfile::tempdir().unwrap();
    let hold = logs.path().join("signal");
    let prompts = logs.path().join("prompts.jsonl");
    let log = prompts.to_str().unwrap();
    let mut project = start(&[
        ("FAKE_CLAUDE_PROMPT_LOG", log),
        ("FAKE_CLAUDE_HOLD_PROMPT", hold.to_str().unwrap()),
        NO_CHANNEL,
    ]);
    let user0 = project.client().await;
    let door = start_door(&user0).await;
    let lone = named(&project, &user0, "lone", None).await;
    drive(&user0, &lone, WORK).await;
    let as_door = client_as(&project, actor(ActorKind::Agent, &door)).await;
    ask(&as_door, &[&lone], false).await.unwrap();
    drive(&user0, &lone, STOP).await;
    let id = notes(&user0, &door, "[wake]", 1).await[0]["id"]
        .as_u64()
        .unwrap();
    let first = taken(&prompts, id).await;
    assert_eq!(status_of(&user0, id).await, "pending");

    project.restart(&[("FAKE_CLAUDE_PROMPT_LOG", log), NO_CHANNEL]);
    let user = project.client().await;
    let m = user
        .request("message.get", json!({ "id": id }))
        .await
        .unwrap();
    assert_eq!(m["status"], "pending", "{m}");
    start_again(&user, &door).await;
    poll_until("the note to be delivered", async || {
        (status_of(&user, id).await == "delivered").then_some(())
    })
    .await;
    let again = poll_until("the wake inbox retry", async || {
        let entries: Vec<_> = typed(&prompts, 2)
            .await
            .into_iter()
            .filter(|entry| entry["inbox"] == format!("rup-{id}"))
            .collect();
        (entries.len() == 2).then_some(entries)
    })
    .await;
    assert_eq!(again[1]["prompt"], first["prompt"]);
    still(&user, &door, "[wake]", 1).await;
}

async fn kind_of(user: &rpc::Client, id: &str) -> String {
    let tree = user.request("rail.tree", Value::Null).await.unwrap();
    let node = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|n| n["id"] == id)
        .unwrap();
    node["status"]["kind"].as_str().unwrap().to_owned()
}

async fn held_child(project: &Project, user: &rpc::Client, parent: &str) -> String {
    let id = user
        .request(
            "agent.spawn",
            json!({"cwd":project.dir.path(), "name":"held", "prompt":"held: go", "parent": parent}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    poll_until("the child past starting", async || {
        (kind_of(user, &id).await != "starting").then_some(())
    })
    .await;
    tokio::time::sleep(Duration::from_millis(600)).await;
    id
}

#[tokio::test]
async fn b56_a_wake_set_right_after_a_spawn_fires_only_after_the_first_turn() {
    let gate = tempfile::tempdir().unwrap();
    let release = gate.path().join("release");
    let log = gate.path().join("prompts.jsonl");
    let project = start(&[
        ("FAKE_CLAUDE_PROMPT_LOG", log.to_str().unwrap()),
        ("FAKE_CLAUDE_HOLD_FIRST_TURN", release.to_str().unwrap()),
        NO_CHANNEL,
    ]);
    let user = project.client().await;
    let door = start_door(&user).await;
    let waiter = named(&project, &user, "waiter", None).await;
    let child = held_child(&project, &user, &door).await;
    let as_w = client_as(&project, actor(ActorKind::Agent, &waiter)).await;
    let reply = ask(&as_w, &[&child], false).await.unwrap();
    assert_eq!(reply["fired"], false, "{reply}");
    still(&user, &waiter, "[wake]", 0).await;
    std::fs::write(&release, "").unwrap();
    assert_eq!(notes(&user, &waiter, "[wake]", 1).await.len(), 1);
    still(&user, &waiter, "[wake]", 1).await;
}

#[tokio::test]
async fn b56_the_pre_prompt_idle_makes_no_digest_push_and_no_idle_kind() {
    let gate = tempfile::tempdir().unwrap();
    let release = gate.path().join("release");
    let log = gate.path().join("prompts.jsonl");
    let project = start(&[
        ("FAKE_CLAUDE_PROMPT_LOG", log.to_str().unwrap()),
        ("FAKE_CLAUDE_HOLD_FIRST_TURN", release.to_str().unwrap()),
        NO_CHANNEL,
    ]);
    let user = project.client().await;
    let door = start_door(&user).await;
    let child = held_child(&project, &user, &door).await;
    assert_ne!(kind_of(&user, &child).await, "idle");
    assert_ne!(kind_of(&user, &door).await, "starting");
    assert!(
        messages(&user, &door, "[digest]")
            .await
            .iter()
            .all(|m| !m["body"].as_str().unwrap().contains("held is idle"))
    );
    std::fs::write(&release, "").unwrap();
    poll_until("the first turn to end", async || {
        (kind_of(&user, &child).await == "idle").then_some(())
    })
    .await;
}

pub(super) const MINUTE_MS: i64 = 60_000;

pub(super) async fn ask_within(
    who: &rpc::Client,
    ids: &[&str],
    within: u32,
) -> Result<Value, rpc::RpcError> {
    who.request("agent.wake", json!({ "ids": ids, "within": within }))
        .await
}

#[tokio::test]
async fn b56c_a_due_time_survives_a_kill_unchanged() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    let clock_path = clock.path().to_str().unwrap().to_owned();
    std::fs::write(clock.path(), "1000000").unwrap();
    let env = [
        (super::daemon::CORE_PERSIST, ""),
        ("RUPD_MESSAGES_CLOCK", clock_path.as_str()),
        ("RUPD_AGENTS_CLOCK", clock_path.as_str()),
    ];
    let mut s = scene(&env).await;
    let reply = ask_within(&s.as_w, &[&s.a], 5).await.unwrap();
    assert_eq!(reply["fired"], false);
    let expected_due: i64 = 1_000_000 + 5 * MINUTE_MS;

    s.project.crash();
    std::fs::write(clock.path(), (1_000_000 + 4 * MINUTE_MS).to_string()).unwrap();
    s.project.restart(&env);
    let user = s.project.client().await;
    let stored_due: Option<i64> = project_db(&s.project)
        .query_row("SELECT due_at FROM wakes LIMIT 1", [], |row| row.get(0))
        .unwrap();
    assert_eq!(stored_due, Some(expected_due));
    still(&user, &s.w, "[wake]", 0).await;

    std::fs::write(clock.path(), expected_due.to_string()).unwrap();
    let found = notes(&user, &s.w, "[wake] deadline", 1).await;
    assert_eq!(found.len(), 1);
    still(&user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b56c_an_overdue_request_fires_its_deadline_once_after_the_restart() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    let clock_path = clock.path().to_str().unwrap().to_owned();
    std::fs::write(clock.path(), "1000000").unwrap();
    let env = [
        (super::daemon::CORE_PERSIST, ""),
        ("RUPD_MESSAGES_CLOCK", clock_path.as_str()),
        ("RUPD_AGENTS_CLOCK", clock_path.as_str()),
    ];
    let mut s = scene(&env).await;
    let reply = ask_within(&s.as_w, &[&s.a], 5).await.unwrap();
    assert_eq!(reply["fired"], false);

    s.project.crash();
    std::fs::write(clock.path(), (1_000_000 + 10 * MINUTE_MS).to_string()).unwrap();
    s.project.restart(&env);
    let user = s.project.client().await;
    let found = notes(&user, &s.w, "[wake] deadline", 1).await;
    assert_eq!(found.len(), 1);
    still(&user, &s.w, "[wake]", 1).await;

    s.project.restart(&env);
    let user = s.project.client().await;
    still(&user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b56c_a_fired_deadline_does_not_fire_again_after_a_kill() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    let clock_path = clock.path().to_str().unwrap().to_owned();
    std::fs::write(clock.path(), "1000000").unwrap();
    let env = [
        (super::daemon::CORE_PERSIST, ""),
        ("RUPD_MESSAGES_CLOCK", clock_path.as_str()),
        ("RUPD_AGENTS_CLOCK", clock_path.as_str()),
    ];
    let mut s = scene(&env).await;
    ask_within(&s.as_w, &[&s.a], 5).await.unwrap();
    std::fs::write(clock.path(), (1_000_000 + 5 * MINUTE_MS).to_string()).unwrap();
    notes(&s.user, &s.w, "[wake] deadline", 1).await;

    s.project.restart(&env);
    let user = s.project.client().await;
    still(&user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b56c_a_finish_during_the_downtime_fires_as_b42_not_as_a_deadline() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    let clock_path = clock.path().to_str().unwrap().to_owned();
    std::fs::write(clock.path(), "1000000").unwrap();
    let env = [
        (super::daemon::CORE_PERSIST, ""),
        ("RUPD_MESSAGES_CLOCK", clock_path.as_str()),
        ("RUPD_AGENTS_CLOCK", clock_path.as_str()),
    ];
    let mut s = scene(&env).await;
    ask_within(&s.as_w, &[&s.a], 5).await.unwrap();
    s.project.crash();

    let db = project_db(&s.project);
    db.execute(
        "INSERT INTO events (event) VALUES (?1)",
        [finished_event(&s.a, contracts::Kind::Idle)],
    )
    .unwrap();
    drop(db);
    std::fs::write(clock.path(), (1_000_000 + 10 * MINUTE_MS).to_string()).unwrap();
    s.project.restart(&env);
    let user = s.project.client().await;
    let found = notes(&user, &s.w, "[wake]", 1).await;
    assert_eq!(found.len(), 1);
    let body = found[0]["body"].as_str().unwrap();
    assert!(body.starts_with("[wake]\n"), "{body}");
    assert!(!body.contains("deadline"), "{body}");
    still(&user, &s.w, "[wake]", 1).await;
}

pub(super) fn null_due_env(clock: &tempfile::NamedTempFile) -> [(&'static str, String); 3] {
    let path = clock.path().to_str().unwrap().to_owned();
    [
        (super::daemon::CORE_PERSIST, String::new()),
        ("RUPD_MESSAGES_CLOCK", path.clone()),
        ("RUPD_AGENTS_CLOCK", path),
    ]
}

pub(super) fn stored_dues(project: &Project) -> Vec<Option<i64>> {
    project_db(project)
        .prepare("SELECT due_at FROM wakes ORDER BY id")
        .unwrap()
        .query_map([], |row| row.get(0))
        .unwrap()
        .map(Result::unwrap)
        .collect()
}

#[tokio::test]
async fn b56d_a_request_saved_without_a_due_time_gets_one_at_the_first_open() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(clock.path(), "1000000").unwrap();
    let owned = null_due_env(&clock);
    let env: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut s = scene(&env).await;
    s.project.crash();
    save_request(&s.project, &s.w, &[&s.a], 0);
    assert_eq!(stored_dues(&s.project), vec![None]);
    std::fs::write(clock.path(), "2000000").unwrap();
    s.project.restart(&env);
    let user = s.project.client().await;
    let assigned = poll_until("the assigned due time", async || {
        let dues = stored_dues(&s.project);
        dues.iter().all(Option::is_some).then_some(dues)
    })
    .await;
    assert_eq!(assigned, vec![Some(2_000_000 + 60 * MINUTE_MS)]);
    still(&user, &s.w, "[wake]", 0).await;
}

#[tokio::test]
async fn b56d_the_deadline_note_fires_for_a_child_stuck_working_after_the_upgrade() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(clock.path(), "1000000").unwrap();
    let owned = null_due_env(&clock);
    let env: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut s = scene(&env).await;
    s.project.crash();
    save_request(&s.project, &s.w, &[&s.a], 0);
    s.project.restart(&env);
    let user = s.project.client().await;
    still(&user, &s.w, "[wake]", 0).await;
    std::fs::write(clock.path(), (1_000_000 + 60 * MINUTE_MS).to_string()).unwrap();
    let found = notes(&user, &s.w, "[wake] deadline", 1).await;
    assert_eq!(found.len(), 1);
    still(&user, &s.w, "[wake]", 1).await;
}

#[tokio::test]
async fn b56d_a_reopen_keeps_the_assigned_due_time_and_a_set_one_is_untouched() {
    let clock = tempfile::NamedTempFile::new().unwrap();
    std::fs::write(clock.path(), "1000000").unwrap();
    let owned = null_due_env(&clock);
    let env: Vec<(&str, &str)> = owned.iter().map(|(k, v)| (*k, v.as_str())).collect();
    let mut s = scene(&env).await;
    ask_within(&s.as_w, &[&s.b], 5).await.unwrap();
    s.project.crash();
    save_request(&s.project, &s.w, &[&s.a], 0);
    s.project.restart(&env);
    let user = s.project.client().await;
    still(&user, &s.w, "[wake]", 0).await;
    let assigned = 1_000_000 + 60 * MINUTE_MS;
    assert_eq!(
        stored_dues(&s.project),
        vec![Some(1_000_000 + 5 * MINUTE_MS), Some(assigned)]
    );
    s.project.crash();
    std::fs::write(clock.path(), (1_000_000 + 30 * MINUTE_MS).to_string()).unwrap();
    s.project.restart(&env);
    let user = s.project.client().await;
    notes(&user, &s.w, "[wake] deadline", 1).await;
    let dues = stored_dues(&s.project);
    assert_eq!(dues, vec![Some(assigned)]);
}
