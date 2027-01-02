use crate::daemon;
use contracts::{EventData, Kind};
use daemon::aimock;
use serde_json::{Value, json};
use std::time::Duration;
mod placement_and_removal;
fn has_note(entry: &serde_json::Value) -> bool {
    entry["body"]["messages"].as_array().is_some_and(|ms| {
        ms.iter().any(|m| {
            m["role"] == "user" && m["content"].to_string().contains("B37 child is needs-you")
        })
    })
}

#[tokio::test]
async fn b37_real_claude_receives_a_note_after_a_scripted_server_error() {
    let hour = [("ROUNDUP_RESUME_DELAY_MS", "3600000")];
    let mut project = daemon::start_real("b37_server_error", &hour);
    let user = project.client().await;
    let mut events = project.subscribed().await;
    let door = user
        .request("rail.createWorkstream", json!({"name":"B37 supervisor","order":{"kind":"work","ask":"What is this Workstream for?","limits":[]}}))
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    user.request("rail.startDoor", json!({"id":door}))
        .await
        .unwrap();
    project
        .next_named(
            "the Door's first idle status",
            &mut events,
            |data| match data {
                EventData::AgentStatus(s) if s.id == door && s.status.kind == Kind::Idle => {
                    Some(())
                }
                _ => None,
            },
        )
        .await;
    let child = user
        .request(
            "agent.spawn",
            json!({"parent":door,"cwd":project.dir.path(),"name":"B37 child","prompt":"B37 prepare child"}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    project
        .model
        .as_ref()
        .unwrap()
        .tool_result("toolu_b37_child_ready")
        .await;
    project
        .next_named(
            "the child's working status",
            &mut events,
            |data| match data {
                EventData::AgentStatus(s)
                    if s.id == child
                        && s.status.kind == Kind::Working
                        && s.status.label == "working" =>
                {
                    Some(())
                }
                _ => None,
            },
        )
        .await;
    project
        .next_named("the child's idle status", &mut events, |data| match data {
            EventData::AgentStatus(s) if s.id == child && s.status.kind == Kind::Idle => Some(()),
            _ => None,
        })
        .await;
    daemon::poll_until("the child's idle Digest in the Door's ledger", async || {
        let ledger = user.request("message.list", json!({"to":door})).await;
        let ledger = ledger.ok()?.to_string();
        (ledger.contains("B37 child is idle") && ledger.contains("open todos: 1")).then_some(())
    })
    .await;
    let setup = user
        .request(
            "message.send",
            json!({"to":door,"kind":"note","body":"B37 setup complete"}),
        )
        .await
        .unwrap();
    let setup_id: u32 = serde_json::from_value(setup["id"].clone()).unwrap();
    let idle_digest = project
        .next_named(
            "the Digest B37 child is idle queued for the Door",
            &mut events,
            |data| match data {
                EventData::MessageSent(m)
                    if m.to == door
                        && m.body.contains("B37 child is idle")
                        && m.body.contains("open todos: 1") =>
                {
                    Some(m)
                }
                _ => None,
            },
        )
        .await;
    let mut awaited = vec![idle_digest.id, setup_id];
    while !awaited.is_empty() {
        let found = project.next_named("receipts", &mut events, |data| match data {
            EventData::MessageDelivered(m) if awaited.contains(&m.id) => Some(m.id),
            _ => None,
        });
        let got = found.await;
        awaited.retain(|id| *id != got);
    }
    tokio::time::timeout(project.bound(), async {
        loop {
            let nodes = project.rail_tree(&user).await;
            let node = nodes.iter().find(|n| n.id == door).unwrap();
            if node.status().unwrap().kind == Kind::Idle {
                match user
                    .request(
                        "agent.prompt",
                        json!({"id":door,"text":"B37 scripted server error"}),
                    )
                    .await
                {
                    Ok(_) => break,
                    Err(e) if e.code == rpc::code::BUSY => {}
                    Err(e) => panic!("{e}"),
                }
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Door went idle after the Digests and took the scripted server error prompt");
    let failed = project
        .next_named(
            "the Door's waiting status after the scripted server error",
            &mut events,
            |data| match data {
                EventData::AgentStatus(s) if s.id == door && s.status.kind == Kind::Blocked => {
                    Some(s)
                }
                _ => None,
            },
        )
        .await;
    assert!(
        failed.status.label.contains("Claude's servers failed"),
        "{}",
        failed.status.label
    );
    let nodes = project.rail_tree(&user).await;
    let live = nodes.iter().find(|n| n.id == door).unwrap();
    assert!(live.terminal_id().is_some());
    assert_eq!(
        live.attempt()
            .as_ref()
            .map(contracts::agent::Ordinal::as_str),
        Some(failed.attempt.as_str())
    );
    project.needs_you(&user, &child).await;
    project
        .next_named(
            "the Digest B37 child is needs-you delivered to the Door",
            &mut events,
            |data| match data {
                EventData::MessageDelivered(m)
                    if m.to == door && m.body.contains("[digest] B37 child is needs-you") =>
                {
                    Some(())
                }
                _ => None,
            },
        )
        .await;
    tokio::time::timeout(project.bound(), async {
        loop {
            let nodes = project.rail_tree(&user).await;
            let node = nodes.iter().find(|n| n.id == door).unwrap();
            if node.status().unwrap().kind == Kind::Idle
                && node
                    .status_revision()
                    .as_ref()
                    .map(contracts::agent::Ordinal::as_str)
                    != Some(failed.status_revision.as_str())
            {
                assert_eq!(
                    node.attempt()
                        .as_ref()
                        .map(contracts::agent::Ordinal::as_str),
                    Some(failed.attempt.as_str())
                );
                break;
            }
            tokio::task::yield_now().await;
        }
    })
    .await
    .expect("the Door went idle with a new status revision after the needs-you note");
    let model = project.model.as_ref().unwrap();
    daemon::poll_until("the Door's model request carrying the note", async || {
        model.journal().iter().any(has_note).then_some(())
    })
    .await;
    let model = project.model.take().unwrap();
    let journal = model.journal();
    assert_eq!(
        journal
            .iter()
            .filter(|e| e["response"]["status"] == 500)
            .count(),
        1,
        "{journal:#?}"
    );
    assert!(
        journal.iter().all(|e| !e["response"]["fixture"].is_null()),
        "{journal:#?}"
    );
    let failed_request = journal
        .iter()
        .position(|e| e["response"]["status"] == 500)
        .unwrap();
    let identity = &journal[failed_request]["headers"]["x-claude-code-session-id"];
    assert!(identity.is_string());
    let following = journal
        .iter()
        .skip(failed_request + 1)
        .find(|e| {
            &e["headers"]["x-claude-code-session-id"] == identity
                && e["body"]["stream"] == true
                && has_note(e)
        })
        .unwrap_or_else(|| panic!("the Door's next model request carries the note: {journal:#?}"));
    assert_eq!(following["response"]["status"], 200);
}

#[tokio::test]
async fn m16_real_claude_runs_tests_with_bash_without_a_run() {
    let project = daemon::start_real("m16_door_child_bash", &[]);
    std::fs::write(project.dir.path().join("test.sh"), "exit 0\n").unwrap();
    std::fs::create_dir_all(project.dir.path().join(".claude")).unwrap();
    std::fs::write(
        project.dir.path().join(".claude/settings.json"),
        r#"{"permissions":{"allow":["Bash(sh test.sh)"]}}"#,
    )
    .unwrap();
    let client = project.subscribed().await;
    let door = client
        .request(
            "rail.createWorkstream",
            json!({"name": "team", "parent": null, "order":{"kind":"work","ask":"What is this Workstream for?","limits":[]}}),
        )
        .await
        .unwrap()["id"]
        .as_str()
        .unwrap()
        .to_owned();
    client
        .request("rail.startDoor", json!({"id": door}))
        .await
        .unwrap();
    let model = project.model.as_ref().unwrap();
    let spawned: Value = serde_json::from_str(
        model.tool_result("toolu_m16_spawn").await["content"]
            .as_str()
            .unwrap(),
    )
    .unwrap();
    let spawned_id = spawned["id"].as_str().unwrap().to_owned();
    let owned = |terminals: &Value, owner: &str| {
        terminals
            .as_array()
            .unwrap()
            .iter()
            .filter(|entry| entry["owner"] == owner)
            .count()
    };
    let before = owned(
        &client.request("terminal.list", Value::Null).await.unwrap(),
        &spawned_id,
    );
    let result = model.tool_result("toolu_m16_bash").await;
    assert_eq!(result["is_error"], json!(null), "{result}");
    let after = owned(
        &client.request("terminal.list", Value::Null).await.unwrap(),
        &spawned_id,
    );
    assert_eq!(after, before, "the child's Bash started no Terminal");
    model.assert_matched();
}

#[tokio::test]
async fn a41_a_leading_slash_runs_the_skill() {
    let project = daemon::start_real("a41_skill", &[]);
    std::fs::write(
        project.dir.path().join("CLAUDE.md"),
        "A41_PROJECT_INSTRUCTIONS",
    )
    .unwrap();
    let skill = project.dir.path().join(".claude/skills/a41-proof");
    std::fs::create_dir_all(&skill).unwrap();
    std::fs::write(skill.join("SKILL.md"), "---\nname: a41-proof\ndescription: Prove Ask delivery preserves skill invocation.\n---\nA41_SKILL_MARKER. Reply with Skill received.\n").unwrap();
    let mut client = project.client().await;
    client
        .request("events.subscribe", Value::Null)
        .await
        .unwrap();
    let node = client.request("rail.createWorkstream", json!({"name":"Skill","order":{"kind":"work","title":"Skill","ask":"A41 initial","limits":[]}})).await.unwrap();
    let id = node["id"].as_str().unwrap();
    client
        .request("rail.startDoor", json!({"id":id, "engine":"claude-code"}))
        .await
        .unwrap();
    tokio::time::timeout(project.bound(), project.next(&mut client, |event| matches!(event, EventData::AgentStatus(status) if status.id == id && status.status.kind == Kind::Idle).then_some(()))).await.unwrap_or_else(|_| panic!("{:?}",project.model.as_ref().unwrap().journal()));
    let ask = client
        .request("ask.send", json!({"text":"@Skill /a41-proof x"}))
        .await
        .unwrap();
    project.next(&mut client, |event| matches!(event, EventData::AskChanged { ask: changed } if changed.id == ask["id"].as_str().unwrap() && changed.parts[0].state == contracts::ask::State::Typed).then_some(())).await;
    let model = project.model.as_ref().unwrap();
    let mut journal = Vec::new();
    tokio::time::timeout(project.bound(), async {
        loop {
            journal = model.journal();
            if journal.iter().any(|entry| {
                entry["body"]["messages"]
                    .to_string()
                    .contains("A41_SKILL_MARKER")
            }) {
                return;
            }
            tokio::time::sleep(Duration::from_millis(25)).await;
        }
    })
    .await
    .unwrap_or_else(|_| panic!("skill request missing from model journal: {journal:#?}"));
    assert!(
        journal.iter().any(|entry| entry["body"]
            .to_string()
            .contains("A41_PROJECT_INSTRUCTIONS")),
        "Project instructions remain available"
    );
    assert!(
        journal.iter().all(|entry| entry["response"]["status"]
            .as_i64()
            .is_some_and(|status| status < 400)),
        "{journal:#?}"
    );
    assert!(
        journal.iter().all(|entry| !entry["body"]["model"]
            .as_str()
            .is_some_and(|model| model.starts_with("claude-haiku"))),
        "named routing made a Placement call"
    );
}

const U5991E_EXIT_BOUND: Duration = Duration::from_secs(7);
