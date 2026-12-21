use std::path::{Path, PathBuf};
use std::time::Duration;

use contracts::{ActorKind, Kind};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};

use super::daemon::{Project, needs_you, poll_until, start};
use super::wake::{
    FAIL, NO_CHANNEL, STOP, WORK, ask, drive, messages, named, notes, scene, start_again,
    status_of, still, taken, typed,
};
use super::{Shim, actor, client_as, rail, socket};

pub async fn carry_quiet_notes(client: &rpc::Client, to: &str, polls: &mut u32) {
    *polls += 1;
    if !(*polls).is_multiple_of(8) {
        return;
    }
    let note = json!({"to":to,"kind":"note","body":"carry the quiet notes"});
    client.request("message.send", note).await.unwrap();
    super::signal(client, to, json!({"hook_event_name": "Stop"})).await;
}

fn env(prompts: &Path) -> [(&str, &str); 1] {
    [("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap())]
}

fn inbox_takes_of(prompts: &Path, id: u64) -> usize {
    let entry = format!("rup-{id}");
    std::fs::read_to_string(prompts)
        .unwrap_or_default()
        .lines()
        .filter(|l| serde_json::from_str::<Value>(l).unwrap()["inbox"] == entry)
        .count()
}

async fn delivered_events(events: &mut rpc::Client, id: u64) -> usize {
    let mut count = 0;
    let quiet = Duration::from_millis(700);
    let mut deadline = tokio::time::Instant::now() + quiet;
    while let Ok(Some(event)) = tokio::time::timeout_at(deadline, events.next_event()).await {
        if let contracts::EventData::MessageDelivered(m) = event.data
            && u64::from(m.id) == id
        {
            count += 1;
            deadline = tokio::time::Instant::now() + quiet;
        }
    }
    count
}

async fn delivered_messages(user: &rpc::Client, to: &str, id: u64) -> usize {
    let listed = user
        .request("message.list", json!({ "to": to }))
        .await
        .unwrap();
    listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["id"] == id && m["status"] == "delivered")
        .count()
}

#[tokio::test]
async fn b46_thirty_idle_edges_deliver_a_pending_note_once() {
    let logs = tempfile::tempdir().unwrap();
    let prompts = logs.path().join("prompts.jsonl");
    let s = scene(&env(&prompts)).await;
    let mut events = s.project.subscribed().await;
    drive(&s.user, &s.a, STOP).await;
    ask(&s.as_w, &[&s.a], false).await.unwrap();
    let id = notes(&s.user, &s.w, "[wake]", 1).await[0]["id"]
        .as_u64()
        .unwrap();
    poll_until("the note to be delivered", async || {
        (status_of(&s.user, id).await == "delivered").then_some(())
    })
    .await;
    for _ in 0..30 {
        drive(&s.user, &s.w, WORK).await;
        drive(&s.user, &s.w, STOP).await;
    }
    assert_eq!(delivered_events(&mut events, id).await, 1);
    assert_eq!(delivered_messages(&s.user, &s.w, id).await, 1);
    assert_eq!(inbox_takes_of(&prompts, id), 1);
}

#[tokio::test]
async fn b46_a_restart_with_a_note_pending_delivers_it_once() {
    let logs = tempfile::tempdir().unwrap();
    let prompts = logs.path().join("prompts.jsonl");
    let mut project = start(&env(&prompts));
    let user0 = project.client().await;
    let door = super::start_door(&user0).await;
    poll_until("the Door's first prompt", async || {
        std::fs::read_to_string(&prompts)
            .ok()
            .filter(|log| !log.is_empty())
    })
    .await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    drive(&user0, &door, WORK).await;
    let lone = named(&project, &user0, "lone", None).await;
    drive(&user0, &lone, WORK).await;
    let as_door = client_as(&project, actor(ActorKind::Agent, &door)).await;
    ask(&as_door, &[&lone], false).await.unwrap();
    drive(&user0, &lone, STOP).await;
    let id = notes(&user0, &door, "[wake]", 1).await[0]["id"]
        .as_u64()
        .unwrap();
    assert_eq!(status_of(&user0, id).await, "pending");
    assert_eq!(inbox_takes_of(&prompts, id), 0);

    project.restart(&env(&prompts));
    let user = project.client().await;
    let mut events = project.subscribed().await;
    start_again(&user, &door).await;
    poll_until("the note to be delivered", async || {
        (status_of(&user, id).await == "delivered").then_some(())
    })
    .await;
    assert_eq!(delivered_events(&mut events, id).await, 1);
    assert_eq!(delivered_messages(&user, &door, id).await, 1);
    assert_eq!(inbox_takes_of(&prompts, id), 1);
}

#[tokio::test]
async fn b46_a_restart_with_a_note_in_flight_delivers_it_once() {
    let logs = tempfile::tempdir().unwrap();
    let hold = logs.path().join("signal");
    let prompts = logs.path().join("prompts.jsonl");
    let mut project = start(&[
        ("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap()),
        ("FAKE_CLAUDE_HOLD_PROMPT", hold.to_str().unwrap()),
        NO_CHANNEL,
    ]);
    let user0 = project.client().await;
    let door = super::start_door(&user0).await;
    let lone = named(&project, &user0, "lone", None).await;
    drive(&user0, &lone, WORK).await;
    let as_door = client_as(&project, actor(ActorKind::Agent, &door)).await;
    ask(&as_door, &[&lone], false).await.unwrap();
    drive(&user0, &lone, STOP).await;
    let id = notes(&user0, &door, "[wake]", 1).await[0]["id"]
        .as_u64()
        .unwrap();
    taken(&prompts, id).await;
    assert_eq!(status_of(&user0, id).await, "pending");
    let before = inbox_takes_of(&prompts, id);

    project.restart(&[
        ("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap()),
        NO_CHANNEL,
    ]);
    let user = project.client().await;
    let mut events = project.subscribed().await;
    start_again(&user, &door).await;
    poll_until("the note to be delivered", async || {
        (status_of(&user, id).await == "delivered").then_some(())
    })
    .await;
    assert_eq!(delivered_events(&mut events, id).await, 1);
    assert_eq!(delivered_messages(&user, &door, id).await, 1);
    assert_eq!(inbox_takes_of(&prompts, id) - before, 1);
}

#[tokio::test]
async fn b46_every_note_has_its_own_id() {
    let s = scene(&[]).await;
    drive(&s.user, &s.a, STOP).await;
    for _ in 0..3 {
        ask(&s.as_w, &[&s.a], false).await.unwrap();
    }
    let found = notes(&s.user, &s.w, "[wake]", 3).await;
    let mut ids: Vec<u64> = found.iter().map(|m| m["id"].as_u64().unwrap()).collect();
    ids.sort_unstable();
    ids.dedup();
    assert_eq!(ids.len(), 3);
}

async fn made(user: &rpc::Client, to: &str) -> Vec<String> {
    let listed = user
        .request("message.list", json!({ "to": to }))
        .await
        .unwrap();
    listed
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["from"]["id"] == "rupd")
        .map(|m| m["body"].as_str().unwrap().to_owned())
        .collect()
}

fn count(bodies: &[String], head: &str) -> usize {
    bodies.iter().filter(|b| b.starts_with(head)).count()
}

async fn name_of(user: &rpc::Client, id: &str) -> String {
    super::daemon::rail_tree(user)
        .await
        .into_iter()
        .find(|node| node.base.id == id)
        .unwrap()
        .base
        .name
}

async fn turns(user: &rpc::Client, to: &str, prompts: &std::path::Path) -> (Vec<String>, usize) {
    (made(user, to).await, typed(prompts, 0).await.len())
}

#[tokio::test]
async fn b47_a_replay_of_status_flips_starts_no_door_turn() {
    let logs = tempfile::tempdir().unwrap();
    let prompts = logs.path().join("prompts.jsonl");
    let comparisons = logs.path().join("comparisons.jsonl");
    let project = start(&[
        ("FAKE_CLAUDE_PROMPT_LOG", prompts.to_str().unwrap()),
        ("RUPD_DIGEST_OBSERVER", comparisons.to_str().unwrap()),
    ]);
    let user = project.client().await;
    let mut startup = project.subscribed().await;
    let door = super::start_door(&user).await;
    for kind in [Kind::Working, Kind::Idle] {
        super::daemon::next(&mut startup, |data| match data {
            contracts::EventData::AgentStatus(status)
                if status.id == door
                    && status.status.kind == kind
                    && status.status.label != "starting" =>
            {
                Some(())
            }
            _ => None,
        })
        .await;
    }
    let child = named(&project, &user, "alpha", Some(&door)).await;
    poll_until("the child's startup to finish", async || {
        let tree = super::daemon::rail_tree(&user).await;
        tree.iter()
            .find(|node| node.id == child)?
            .status()
            .as_ref()
            .filter(|status| status.kind == Kind::Idle)
            .map(|_| ())
    })
    .await;
    project.spool_drained().await;
    let as_child = client_as(&project, actor(ActorKind::Agent, &child)).await;
    as_child
        .request(
            "message.send",
            json!({ "to": door, "kind": "note", "body": "found it" }),
        )
        .await
        .unwrap();
    drive(&user, &child, WORK).await;
    let as_door = client_as(&project, actor(ActorKind::Agent, &door)).await;
    let digest = as_door
        .request("agent.digest", json!({"id": door}))
        .await
        .unwrap();
    assert_eq!(digest["children"][0]["last"], "found it (just now)");
    let revision = super::daemon::rail_tree(&user)
        .await
        .into_iter()
        .find(|node| node.id == child)
        .unwrap()
        .status_revision();
    poll_until("the child's working Digest comparison", async || {
        std::fs::read_to_string(&comparisons)
            .unwrap()
            .split_inclusive('\n')
            .filter(|line| line.ends_with('\n'))
            .any(|line| {
                let snapshot: Value = serde_json::from_str(line).unwrap();
                snapshot["nodes"].as_array().unwrap().iter().any(|node| {
                    node["id"] == child
                        && node["status_revision"] == json!(revision)
                        && node["status"]["kind"] == "working"
                })
            })
            .then_some(())
    })
    .await;
    poll_until("all setup notes to be delivered", async || {
        let listed = user
            .request("message.list", json!({ "to": door }))
            .await
            .unwrap();
        listed
            .as_array()
            .unwrap()
            .iter()
            .all(|m| m["status"] == "delivered" || m["status"] == "dropped")
            .then_some(())
    })
    .await;
    let mut polls = 7;
    carry_quiet_notes(&user, &door, &mut polls).await;
    tokio::time::sleep(Duration::from_secs(2)).await;
    let before = turns(&user, &door, &prompts).await;
    for _ in 0..5 {
        drive(&user, &child, STOP).await;
        drive(&user, &child, WORK).await;
    }
    tokio::time::sleep(Duration::from_secs(1)).await;
    let after = turns(&user, &door, &prompts).await;
    assert_eq!(after, before);
}

#[tokio::test]
async fn b47_a_note_is_made_for_a_wake_needs_you_error_or_end() {
    let s = scene(&[]).await;
    let as_door = client_as(&s.project, actor(ActorKind::Agent, &s.door)).await;
    let err = named(&s.project, &s.user, "erring", Some(&s.door)).await;
    let need = named(&s.project, &s.user, "needing", Some(&s.door)).await;
    let end = named(&s.project, &s.user, "ending", Some(&s.door)).await;
    ask(&as_door, &[&s.a], true).await.unwrap();
    drive(&s.user, &s.a, STOP).await;
    drive(&s.user, &err, WORK).await;
    drive(&s.user, &err, FAIL).await;
    needs_you(&s.user, &need).await;
    s.user
        .request("agent.stop", json!({ "id": end }))
        .await
        .unwrap();
    let (e, n, d) = (
        name_of(&s.user, &err).await,
        name_of(&s.user, &need).await,
        name_of(&s.user, &end).await,
    );
    poll_until("the four notes", async || {
        let bodies = made(&s.user, &s.door).await;
        let digests = bodies.iter().filter(|b| b.starts_with("[digest] "));
        let entries: Vec<String> = digests
            .flat_map(|b| super::daemon::rollup_entries(b))
            .collect();
        (count(&bodies, "[wake]") == 1
            && count(&entries, &format!("{e} is error")) == 1
            && count(&entries, &format!("{n} is needs-you")) == 1
            && count(&entries, &format!("{d} is done")) == 1)
            .then_some(())
    })
    .await;
}

#[tokio::test]
async fn b47_the_same_agent_and_kind_twice_is_one_note() {
    let s = scene(&[]).await;
    let a = name_of(&s.user, &s.a).await;
    let head = format!("[digest] {a} is error");
    drive(&s.user, &s.a, WORK).await;
    drive(&s.user, &s.a, FAIL).await;
    poll_until("the first note", async || {
        (count(&made(&s.user, &s.door).await, &head) == 1).then_some(())
    })
    .await;
    drive(&s.user, &s.a, WORK).await;
    drive(&s.user, &s.a, FAIL).await;
    tokio::time::sleep(Duration::from_secs(1)).await;
    assert_eq!(count(&made(&s.user, &s.door).await, &head), 1);
}

#[tokio::test]
async fn b47_the_same_kind_after_another_kind_is_a_new_note() {
    let s = scene(&[]).await;
    let a = name_of(&s.user, &s.a).await;
    let error = format!("[digest] {a} is error");
    let needs = format!("[digest] {a} is needs-you");
    drive(&s.user, &s.a, WORK).await;
    drive(&s.user, &s.a, FAIL).await;
    poll_until("the error note", async || {
        (count(&made(&s.user, &s.door).await, &error) == 1).then_some(())
    })
    .await;
    needs_you(&s.user, &s.a).await;
    poll_until("the needs-you note", async || {
        (count(&made(&s.user, &s.door).await, &needs) == 1).then_some(())
    })
    .await;
    drive(&s.user, &s.a, WORK).await;
    drive(&s.user, &s.a, FAIL).await;
    poll_until("the second error note", async || {
        (count(&made(&s.user, &s.door).await, &error) == 2).then_some(())
    })
    .await;
}

#[tokio::test]
async fn b48_a_wake_that_fires_nothing_says_already_working() {
    let s = scene(&[]).await;
    drive(&s.user, &s.a, STOP).await;
    let all = ask(&s.as_w, &[&s.a, &s.b], false).await.unwrap();
    assert_eq!(all["fired"], false);
    assert_eq!(all["why"], "already working");
    drive(&s.user, &s.a, WORK).await;
    let any = ask(&s.as_w, &[&s.a, &s.b], true).await.unwrap();
    assert_eq!(any["fired"], false);
    assert_eq!(any["why"], "already working");
    drive(&s.user, &s.a, STOP).await;
    let fired = ask(&s.as_w, &[&s.a], false).await.unwrap();
    assert_eq!(fired["fired"], true);
    assert!(fired.get("why").is_none(), "{fired}");
}

#[tokio::test]
async fn b48_the_mcp_tool_returns_why() {
    let s = scene(&[]).await;
    let mut shim = super::Shim::start(&s.project, &s.w).await;
    let reply = shim
        .call("agent_wake", json!({ "ids": [s.a, s.b], "any": false }))
        .await;
    assert_eq!(reply["fired"], false);
    assert_eq!(reply["why"], "already working");
}

#[tokio::test]
async fn b48_the_message_list_and_the_digest_return_equal_state_after_the_same_events() {
    let s = scene(&[]).await;
    let as_a = client_as(&s.project, actor(ActorKind::Agent, &s.a)).await;
    as_a.request(
        "message.send",
        json!({ "to": s.door, "kind": "note", "body": "found it" }),
    )
    .await
    .unwrap();
    as_a.request("todo.create", json!({ "title": "check" }))
        .await
        .unwrap();
    let name = super::daemon::rail_tree(&s.user)
        .await
        .into_iter()
        .find(|node| node.base.id == s.a)
        .unwrap()
        .base
        .name;
    let mut polls = 0_u32;
    let pushed = poll_until("the push", async || {
        carry_quiet_notes(&s.user, &s.door, &mut polls).await;
        let listed = s
            .user
            .request("message.list", json!({ "to": s.door }))
            .await
            .unwrap();
        listed
            .as_array()
            .unwrap()
            .iter()
            .filter(|m| m["from"]["id"] == "rupd")
            .filter(|m| m["body"].as_str().unwrap().starts_with("[digest] "))
            .flat_map(|m| super::daemon::rollup_entries(m["body"].as_str().unwrap()))
            .map(|text| super::entry_of(&text))
            .rfind(|e| e["name"] == name.as_str() && e["kind"] == "working" && e["todos"] == 1)
    })
    .await;
    let digest = super::digest_of(&s.user, &s.door).await.unwrap();
    let read = digest["children"]
        .as_array()
        .unwrap()
        .iter()
        .find(|c| c["name"] == name.as_str())
        .unwrap();
    for field in ["kind", "todos", "pads"] {
        assert_eq!(read[field], pushed[field], "{field}");
    }
    assert_eq!(pushed["last"], "found it");
    assert_eq!(read["last"], "found it (just now)");
}

async fn end_note(
    s: &super::wake::Scene,
    summary: Option<&str>,
    terminal_text: Option<&str>,
) -> String {
    let child = named(&s.project, &s.user, "finder", Some(&s.door)).await;
    drive(&s.user, &child, WORK).await;
    if let Some(text) = terminal_text {
        let terminal = super::daemon::rail_tree(&s.user)
            .await
            .into_iter()
            .find(|node| node.id == child)
            .unwrap()
            .terminal_id()
            .unwrap();
        use base64::Engine;
        s.user
            .request(
                "terminal.write",
                json!({ "id": terminal, "data": base64::engine::general_purpose::STANDARD.encode(format!("{text}\n")) }),
            )
            .await
            .unwrap();
    }
    if let Some(text) = summary {
        let as_child = client_as(&s.project, actor(ActorKind::Agent, &child)).await;
        as_child
            .request(
                "message.send",
                json!({ "to": s.door, "kind": "note", "body": text }),
            )
            .await
            .unwrap();
    }
    s.user
        .request("agent.stop", json!({ "id": child }))
        .await
        .unwrap();
    poll_until("the end note", async || {
        made(&s.user, &s.door).await.into_iter().find_map(|body| {
            let rest = &body[body.find("finder is done")?..];
            let mut lines = rest.lines();
            let first = lines.next()?;
            let own = lines.take_while(|line| line.starts_with("  "));
            Some(format!(
                "[digest] {}",
                [first]
                    .into_iter()
                    .chain(own)
                    .collect::<Vec<_>>()
                    .join("\n")
            ))
        })
    })
    .await
}

fn entry_text_of(body: &str) -> String {
    let entry = body.strip_prefix("[digest] ").unwrap();
    entry
        .lines()
        .filter(|line| !line.starts_with("  ("))
        .collect::<Vec<_>>()
        .join("\n")
}

fn last_of(body: &str) -> String {
    super::entry_of(&entry_text_of(body))["last"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[tokio::test]
async fn b49_a_5000_byte_summary_gives_a_note_of_at_most_600_bytes() {
    let s = scene(&[]).await;
    let note = end_note(&s, Some(&"a".repeat(5000)), None).await;
    let last = last_of(&note);
    assert!(
        last.len() <= 600 && last.ends_with("[cut]"),
        "{}",
        last.len()
    );
    assert!(last.len() >= 100, "{}", last.len());
    assert!(entry_text_of(&note).len() <= 1024, "{}", note.len());
}

#[tokio::test]
async fn b49_a_child_that_ends_with_no_summary_gives_ended_with_no_finding() {
    let s = scene(&[]).await;
    let note = end_note(&s, None, None).await;
    assert_eq!(last_of(&note), "ended with no finding");
}

#[tokio::test]
async fn b49_the_note_never_holds_the_terminal_reply() {
    let s = scene(&[]).await;
    let note = end_note(&s, None, Some("ZEBRA")).await;
    assert!(!note.contains("ZEBRA"), "{note}");
    assert_eq!(last_of(&note), "ended with no finding");
}

#[tokio::test]
async fn t18_three_changes_in_a_turn_one_message_with_a_real_agent() {
    let s = scene(&[]).await;
    let owner = json!({ "kind": "agent", "id": s.a });
    for title in ["One", "Two", "Three"] {
        s.user
            .request("todo.create", json!({ "title": title, "owner": owner }))
            .await
            .unwrap();
    }
    tokio::time::sleep(Duration::from_millis(600)).await;
    assert!(
        notes(&s.user, &s.a, "[todos]", 0).await.is_empty(),
        "nothing is sent mid-turn"
    );
    drive(&s.user, &s.a, STOP).await;
    let sent = notes(&s.user, &s.a, "[todos]", 1).await;
    let body = sent[0]["body"].as_str().unwrap();
    for title in ["One", "Two", "Three"] {
        assert!(
            body.contains(&format!("- {title}: assigned to you")),
            "{body}"
        );
    }
    still(&s.user, &s.a, "[todos]", 1).await;
}

fn agent_owner(id: &str) -> Value {
    json!({ "kind": "agent", "id": id })
}

async fn todo(user: &rpc::Client, title: &str, owner: Option<Value>) -> u64 {
    let made = user
        .request("todo.create", json!({ "title": title, "owner": owner }))
        .await
        .unwrap();
    made["id"].as_u64().unwrap()
}

async fn handoffs(user: &rpc::Client, to: &str) -> Vec<String> {
    messages(user, to, "Next:")
        .await
        .iter()
        .map(|m| m["body"].as_str().unwrap().to_owned())
        .collect()
}

async fn turn(user: &rpc::Client, id: &str) {
    drive(user, id, WORK).await;
    drive(user, id, STOP).await;
}

#[tokio::test]
async fn t25_an_idle_owner_gets_one_message_for_its_first_open_todo() {
    let s = scene(&[]).await;
    let first = todo(&s.user, "Fix login", Some(agent_owner(&s.a))).await;
    todo(&s.user, "Later", Some(agent_owner(&s.a))).await;
    drive(&s.user, &s.a, STOP).await;
    let sent = notes(&s.user, &s.a, "Next:", 1).await;
    assert_eq!(sent[0]["body"], format!("Next: #{first} Fix login"));
    assert_eq!(sent[0]["kind"], "note");
    still(&s.user, &s.a, "Next:", 1).await;
    let history = s
        .user
        .request("todo.getHistory", json!({ "id": first }))
        .await
        .unwrap();
    let handed: Vec<&Value> = history["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["handed"]["id"] == s.a.as_str())
        .collect();
    assert_eq!(handed.len(), 1);
    assert_eq!(handed[0]["before"], handed[0]["after"]);
}

#[tokio::test]
async fn t25_a_busy_owner_gets_none_until_idle() {
    let s = scene(&[]).await;
    todo(&s.user, "Fix login", Some(agent_owner(&s.a))).await;
    for event in [WORK, FAIL] {
        drive(&s.user, &s.a, event).await;
    }
    still(&s.user, &s.a, "Next:", 0).await;
    turn(&s.user, &s.a).await;
    notes(&s.user, &s.a, "Next:", 1).await;
}

#[tokio::test]
async fn t25_a_blocked_todo_is_skipped_until_unblocked() {
    let s = scene(&[]).await;
    let blocker = todo(&s.user, "Blocker", Some(agent_owner(&s.b))).await;
    let blocked = s
        .user
        .request(
            "todo.create",
            json!({ "title": "Waits", "owner": agent_owner(&s.a), "blockers": [blocker] }),
        )
        .await
        .unwrap()["id"]
        .as_u64()
        .unwrap();
    drive(&s.user, &s.a, STOP).await;
    still(&s.user, &s.a, "Next:", 0).await;
    s.user
        .request("todo.complete", json!({ "id": blocker }))
        .await
        .unwrap();
    turn(&s.user, &s.a).await;
    let sent = notes(&s.user, &s.a, "Next:", 1).await;
    assert_eq!(sent[0]["body"], format!("Next: #{blocked} Waits"));
}

#[tokio::test]
async fn t25_a_second_idle_without_a_change_sends_nothing() {
    let s = scene(&[]).await;
    todo(&s.user, "Fix login", Some(agent_owner(&s.a))).await;
    drive(&s.user, &s.a, STOP).await;
    notes(&s.user, &s.a, "Next:", 1).await;
    turn(&s.user, &s.a).await;
    turn(&s.user, &s.a).await;
    still(&s.user, &s.a, "Next:", 1).await;
}

#[tokio::test]
async fn t25_me_unassigned_done_and_foreign_todos_are_never_handed() {
    let s = scene(&[]).await;
    todo(
        &s.user,
        "Mine",
        Some(json!({ "kind": "user", "id": "you" })),
    )
    .await;
    todo(&s.user, "Nobody", None).await;
    todo(&s.user, "Theirs", Some(agent_owner(&s.b))).await;
    let done = todo(&s.user, "Done", Some(agent_owner(&s.a))).await;
    s.user
        .request("todo.complete", json!({ "id": done }))
        .await
        .unwrap();
    drive(&s.user, &s.a, STOP).await;
    still(&s.user, &s.a, "Next:", 0).await;
}

#[tokio::test]
async fn t25_reassigning_hands_it_to_the_new_owner_once() {
    let s = scene(&[]).await;
    let id = todo(&s.user, "Fix login", Some(agent_owner(&s.a))).await;
    drive(&s.user, &s.a, STOP).await;
    notes(&s.user, &s.a, "Next:", 1).await;
    s.user
        .request(
            "todo.assign",
            json!({ "id": id, "owner": agent_owner(&s.b) }),
        )
        .await
        .unwrap();
    drive(&s.user, &s.b, STOP).await;
    notes(&s.user, &s.b, "Next:", 1).await;
    turn(&s.user, &s.b).await;
    still(&s.user, &s.b, "Next:", 1).await;
    s.user
        .request(
            "todo.assign",
            json!({ "id": id, "owner": agent_owner(&s.a) }),
        )
        .await
        .unwrap();
    turn(&s.user, &s.a).await;
    notes(&s.user, &s.a, "Next:", 2).await;
    turn(&s.user, &s.a).await;
    still(&s.user, &s.a, "Next:", 2).await;
    assert_eq!(handoffs(&s.user, &s.b).await.len(), 1);
}

#[tokio::test]
async fn t25_a_restart_sends_nothing() {
    let mut s = scene(&[]).await;
    let id = todo(&s.user, "Fix login", Some(agent_owner(&s.a))).await;
    todo(&s.user, "Later", Some(agent_owner(&s.b))).await;
    drive(&s.user, &s.a, STOP).await;
    notes(&s.user, &s.a, "Next:", 1).await;
    s.project.restart(&[]);
    let user = s.project.client().await;
    still(&user, &s.a, "Next:", 1).await;
    still(&user, &s.b, "Next:", 0).await;
    let history = user
        .request("todo.getHistory", json!({ "id": id }))
        .await
        .unwrap();
    let handed = history["changes"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["handed"]["id"] == s.a.as_str())
        .count();
    assert_eq!(handed, 1);
}

#[tokio::test]
async fn al1_a_door_tool_reply_naming_an_agent_carries_its_link() {
    let project = start(&[]);
    let user = project.client().await;
    let rail = rail(&project, &user).await;
    let key = user.request("daemon.ping", Value::Null).await.unwrap()["projectKey"]
        .as_str()
        .unwrap()
        .to_owned();
    let link = |id: &str| format!("roundup://agent/{id}?project={key}");
    let mut door = Shim::start(&project, &rail.m).await;

    let digest = door.call("agent_digest", json!({})).await;
    let links: Vec<_> = digest["children"]
        .as_array()
        .unwrap()
        .iter()
        .map(|entry| entry["link"].as_str().unwrap().to_owned())
        .collect();
    assert_eq!(links, [link(&rail.a), link(&rail.b)]);

    let tree = door.call("rail_tree", json!({})).await;
    let named = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["id"] == rail.a)
        .unwrap();
    assert_eq!(named["link"], link(&rail.a));
}

fn lossy_daemon(
    project: &Project,
    method: &'static str,
    pass: usize,
    refuse: bool,
) -> (tempfile::TempDir, PathBuf) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("lossy.sock");
    let listener = tokio::net::UnixListener::bind(&path).unwrap();
    let real = socket(project);
    tokio::spawn(async move {
        while let Ok((shim, _)) = listener.accept().await {
            let Ok(daemon) = tokio::net::UnixStream::connect(&real).await else {
                continue;
            };
            let (shim_read, shim_write) = shim.into_split();
            let shim_write = std::sync::Arc::new(tokio::sync::Mutex::new(shim_write));
            let (mut daemon_read, mut daemon_write) = daemon.into_split();
            let back = shim_write.clone();
            tokio::spawn(async move {
                let mut lines = BufReader::new(shim_read).lines();
                let mut seen = 0;
                while let Ok(Some(line)) = lines.next_line().await {
                    let frame: Value = serde_json::from_str(&line).unwrap_or_default();
                    if frame["method"] == method {
                        seen += 1;
                    }
                    if frame["method"] != method || seen <= pass {
                        let _ = daemon_write.write_all(format!("{line}\n").as_bytes()).await;
                    } else if refuse {
                        let error = json!({ "jsonrpc": "2.0", "id": frame["id"],
                            "error": { "code": -32603, "message": "refused" } });
                        let _ = back
                            .lock()
                            .await
                            .write_all(format!("{error}\n").as_bytes())
                            .await;
                    }
                }
            });
            tokio::spawn(async move {
                let mut buf = [0u8; 8192];
                while let Ok(n) = daemon_read.read(&mut buf).await {
                    if n == 0 || shim_write.lock().await.write_all(&buf[..n]).await.is_err() {
                        break;
                    }
                }
            });
        }
    });
    (dir, path)
}

#[tokio::test]
async fn al6_a_failed_link_lookup_returns_the_reply_without_links() {
    let project = start(&[]);
    let user = project.client().await;
    let rail = rail(&project, &user).await;
    for (method, pass, refuse) in [("daemon.ping", 0, false), ("rail.tree", 1, true)] {
        let (_dir, path) = lossy_daemon(&project, method, pass, refuse);
        let mut door = Shim::start_at(&path, &rail.m).await;
        let reply = door
            .request(
                "tools/call",
                json!({ "name": "rail_tree", "arguments": {} }),
            )
            .await;
        assert_ne!(reply["isError"], true, "{method}: {reply}");
        let tree: Value =
            serde_json::from_str(reply["content"][0]["text"].as_str().unwrap()).unwrap();
        let nodes = tree.as_array().unwrap();
        assert!(nodes.iter().any(|n| n["id"] == rail.a), "{method}: {tree}");
        assert!(
            nodes.iter().all(|n| n.get("link").is_none()),
            "{method}: {tree}"
        );

        let pad = door
            .request(
                "tools/call",
                json!({ "name": "pad_create", "arguments": { "name": format!("al6 {method}") } }),
            )
            .await;
        assert_ne!(pad["isError"], true, "{method}: {pad}");
        let pad: Value = serde_json::from_str(pad["content"][0]["text"].as_str().unwrap()).unwrap();
        assert_eq!(pad["name"], format!("al6 {method}"));
        assert_eq!(
            pad.get("link").is_none(),
            method == "daemon.ping",
            "{method}: {pad}"
        );
    }
}

#[tokio::test]
async fn al7_pad_and_todo_replies_carry_their_link() {
    let project = start(&[]);
    let user = project.client().await;
    let rail = rail(&project, &user).await;
    let key = user.request("daemon.ping", Value::Null).await.unwrap()["projectKey"]
        .as_str()
        .unwrap()
        .to_owned();
    let pad_link = format!("roundup://pad/plan%3A%20v1?project={key}");
    let mut agent = Shim::start(&project, &rail.a).await;

    let pad = agent
        .call("pad_create", json!({ "name": "plan: v1", "text": "hi" }))
        .await;
    assert_eq!(pad["link"], pad_link);
    assert_eq!(
        agent.call("pad_read", json!({ "name": "plan: v1" })).await["link"],
        pad_link
    );
    let listed = agent.call("pad_list", json!({})).await;
    assert!(
        listed
            .as_array()
            .unwrap()
            .iter()
            .any(|p| p["link"] == pad_link),
        "{listed}"
    );
    let todo = agent.call("todo_create", json!({ "title": "Fix" })).await;
    let id = todo["id"].as_u64().unwrap();
    let todo_link = format!("roundup://todo/{id}?project={key}");
    assert_eq!(todo["link"], todo_link);
    assert_eq!(
        agent.call("todo_get", json!({ "id": id })).await["link"],
        todo_link
    );
    let listed = agent.call("todo_list", json!({})).await;
    assert!(
        listed["todos"]
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["link"] == todo_link),
        "{listed}"
    );

    let read = agent.call("link_read", json!({ "url": pad_link })).await;
    assert_eq!(read["pad"]["name"], "plan: v1");
    let read = agent.call("link_read", json!({ "url": todo_link })).await;
    assert_eq!(read["todo"]["id"], id);

    let cli = |args: &[&str]| -> Value {
        let out = std::process::Command::new(env!("CARGO_BIN_EXE_rup"))
            .args(args)
            .arg("--json")
            .env("RUPD_SOCKET", socket(&project))
            .env("ROUNDUP_AGENT", &rail.a)
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(0), "{out:?}");
        serde_json::from_slice(&out.stdout).unwrap()
    };
    assert_eq!(cli(&["pad", "read", "plan: v1"])["link"], pad_link);
    assert_eq!(cli(&["todo", "get", &id.to_string()])["link"], todo_link);
}
