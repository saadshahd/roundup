use std::sync::{Arc, Mutex};
use std::time::Duration;

use agents::ASLEEP;
use contracts::agent::{EndedBy, RailNode, Wait, WaitKind};
use contracts::{EventData, Kind};
use serde_json::{Value, json};

use crate::common::{Fixture, until_file, until_holds};
use crate::ise8838::idle_job;
use crate::resume::{CONVERSATION, agent_ctx};
use crate::steer::{paste, read, signal, steer, typed, until_typed, verbatim};

const PROGRAM: &str = "echo kept line; echo $$ > pid; exec sleep 300";

async fn node(f: &Fixture, id: &str) -> RailNode {
    f.tree().await.into_iter().find(|n| n.id == id).unwrap()
}

async fn idle_door(f: &Fixture) -> String {
    let id = f.workstream("ship", None).await;
    f.call("rail.startDoor", json!({"id": id})).await.unwrap();
    f.session_start(&id, CONVERSATION, "startup").await.unwrap();
    let attempt = f.attempt(&id).await;
    for event in ["UserPromptSubmit", "Stop"] {
        f.signal_payload(&id, &attempt, json!({"hook_event_name": event}))
            .await
            .unwrap();
    }
    id
}

fn unmoved(node: &RailNode) -> Vec<Value> {
    let node = serde_json::to_value(node).unwrap();
    [
        "/name",
        "/order",
        "/parent",
        "/worktree",
        "/attempt",
        "/conversation",
        "/has_conversation",
        "/waits",
        "/status/kind",
        "/status/finished",
    ]
    .map(|kept| node.pointer(kept).cloned().unwrap_or_default())
    .into()
}

async fn ends(f: &mut Fixture, id: &str) -> (usize, usize) {
    let (mut statuses, mut completions) = (0, 0);
    while let Ok(event) = tokio::time::timeout(Duration::from_millis(300), f.events.recv()).await {
        match event.unwrap().data {
            EventData::AgentStatus(status) if status.id == id => {
                assert!(!status.ended);
                assert_eq!(status.status.label, ASLEEP);
                statuses += 1;
            }
            EventData::AgentCompleted(_) => completions += 1,
            _ => {}
        }
    }
    (statuses, completions)
}

#[tokio::test]
async fn asl5_a_sleep_keeps_the_agent_and_its_kind() {
    for role in ["job", "consult", "door"] {
        let mut f = Fixture::running(PROGRAM);
        let id = match role {
            "door" => idle_door(&f).await,
            role => idle_job(&f, role).await.0,
        };
        let wait = Wait {
            id: "wake:1".into(),
            kind: WaitKind::Wake,
            name: "builder".into(),
            command: None,
            endable: true,
            since: Some(1),
        };
        f.agents.set_waits([(id.clone(), 1)].into()).await;
        f.agents
            .set_listed_waits([(id.clone(), vec![wait])].into())
            .await;
        let awake = node(&f, &id).await;
        f.events = f.bus.subscribe();

        f.agents.sleep_for_test(&id).await.unwrap();

        assert_eq!(ends(&mut f, &id).await, (1, 0), "{role}");
        let asleep = node(&f, &id).await;
        assert_eq!(unmoved(&asleep), unmoved(&awake), "{role}");
        assert_eq!(awake.status().unwrap().kind, Kind::Blocked);
        let status = asleep.status().unwrap();
        assert_eq!(status.label, ASLEEP);
        assert!(status.since >= awake.status().unwrap().since);
        let door = asleep.door().unwrap();
        assert_eq!(door.ended_by, Some(EndedBy::Asleep));
        assert!(door.can_resume);
        assert_eq!(door.terminal_id, None);
        assert_eq!(door.waits.len(), 2);
    }
}

#[tokio::test]
async fn asl16_the_kept_output_outlives_the_program() {
    let f = Fixture::running(PROGRAM);
    let (id, _) = idle_job(&f, "job").await;
    f.agents.sleep_for_test(&id).await.unwrap();

    let kept = node(&f, &id).await.door().unwrap().kept_terminal.clone();
    let screen = f.terminals.read_screen(&kept.unwrap(), None).unwrap();
    assert!(format!("{screen:?}").contains("kept line"));

    let f = f.reopen();
    assert_eq!(node(&f, &id).await.door().unwrap().kept_terminal, None);
}

const SLEPT: &str =
    "roundup slept your idle program; the user did not interrupt you. Go on with your order.";

const PROMPTED: &str = "stty raw isig -echo; echo \"$PWD $@\" >> argv; echo $$ > pid; \
     printf '\\033]0;\\342\\234\\263 Claude Code\\007'; exec cat >> typed";

const SLOW_TO_END: &str = "stty raw isig -echo; echo \"$PWD $@\" >> argv; echo $$ > pid; \
     trap 'echo asked > asked; until [ -e go ]; do sleep 0.02; done; exit 0' INT; \
     printf '\\033]0;\\342\\234\\263 Claude Code\\007'; \
     exec 3<&0; cat >> typed <&3 & while :; do sleep 0.02; done";

fn launches(f: &Fixture) -> usize {
    read(&f.dir.path().join("argv")).lines().count()
}

async fn acknowledged(f: &Fixture, id: &str, old: &str, launched: usize) {
    f.until_attempt_changed(id, old).await;
    until_holds("the wake's launch", || launches(f) == launched).await;
    f.session_start(id, CONVERSATION, "resume").await.unwrap();
}

#[tokio::test]
async fn asl8_a_prompt_wakes_and_is_typed_once() {
    for (by_user, text, expected) in [
        (true, "carry on", paste("carry on")),
        (true, "/compact", verbatim("/compact")),
        (false, "carry on", paste(&format!("{SLEPT}\ncarry on"))),
    ] {
        let f = Arc::new(Fixture::running(PROMPTED));
        let id = idle_job(&f, "job").await.0;
        let (old, rows) = (f.attempt(&id).await, f.tree().await.len());
        f.agents.sleep_for_test(&id).await.unwrap();
        std::fs::remove_file(typed(&f)).ok();
        let before = launches(&f);

        let call = if by_user {
            steer(&f, &id, text)
        } else {
            let door = f.tree().await[0].id.clone();
            let (f, id, ctx) = (Arc::clone(&f), id.clone(), agent_ctx(&f, &door));
            tokio::spawn(async move {
                let params = json!({"id": id, "text": text});
                rpc::Module::call(&f.agents, &ctx, "agent.prompt", params).await
            })
        };
        acknowledged(&f, &id, &old, before + 1).await;
        until_typed(&f, expected.len()).await;
        signal(&f, &id, "UserPromptSubmit").await;
        call.await.unwrap().unwrap();

        assert_eq!(read(&typed(&f)), expected);
        assert_eq!(launches(&f), before + 1);
        assert_eq!(f.tree().await.len(), rows);
    }
}

#[tokio::test]
async fn asl10_wake_resumes_without_a_turn() {
    for waiting in [false, true] {
        let f = Arc::new(Fixture::running(PROMPTED));
        let id = idle_job(&f, "job").await.0;
        if waiting {
            f.agents.set_waits([(id.clone(), 1)].into()).await;
        }
        let kind = node(&f, &id).await.status().unwrap().kind;
        f.agents.sleep_for_test(&id).await.unwrap();
        std::fs::remove_file(typed(&f)).ok();
        let slept = node(&f, &id).await.status().unwrap().since;
        let old = f.attempt(&id).await;
        let notes = f.inbox().len();

        let waking = {
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.resume(&id).await })
        };
        acknowledged(&f, &id, &old, 3).await;
        waking.await.unwrap().unwrap();

        let awake = node(&f, &id).await;
        let status = awake.status().unwrap();
        assert_eq!(status.kind, kind);
        assert_ne!(status.label, ASLEEP);
        assert!(status.since >= slept);
        assert_eq!(awake.door().unwrap().ended_by, None);
        let argv = read(&f.dir.path().join("argv"));
        let wake = argv.lines().last().unwrap();
        assert!(wake.contains(&format!("--resume {CONVERSATION}")), "{wake}");
        assert!(!argv.contains(SLEPT), "{argv}");
        assert_eq!(f.inbox().len(), notes);
        assert_eq!(read(&typed(&f)), "");
    }
}

#[tokio::test]
async fn asl4_input_racing_the_sleep_is_never_lost() {
    for input in ["key", "steer", "message"] {
        let f = Arc::new(Fixture::running(PROMPTED));
        let id = idle_job(&f, "job").await.0;
        let attempt = f.attempt(&id).await;
        let chosen = f.agents.rest_for_test(&id).await.unwrap();
        let steered = match input {
            "key" => {
                let terminal = node(&f, &id).await.terminal_id().unwrap().to_owned();
                f.terminals.write_user(&terminal, b"x").await.unwrap();
                None
            }
            "message" => {
                f.agents.listen_for_test(&id, Arc::default()).await.unwrap();
                f.agents.inbox_write(&id, &[note()]).await.unwrap();
                None
            }
            _ => {
                let steered = steer(&f, &id, "carry on");
                until_typed(&f, paste("carry on").len()).await;
                Some(steered)
            }
        };

        assert!(
            f.agents.sleep_from_for_test(&id, chosen).await.is_err(),
            "{input}"
        );

        if let Some(steered) = steered {
            signal(&f, &id, "UserPromptSubmit").await;
            steered.await.unwrap().unwrap();
        }
        let node = node(&f, &id).await;
        assert_ne!(node.status().unwrap().label, ASLEEP);
        assert_eq!(node.attempt().map(String::from), Some(attempt));
    }
    for message in [false, true] {
        let f = Arc::new(Fixture::running(SLOW_TO_END));
        let id = idle_job(&f, "job").await.0;
        let (old, notes) = (f.attempt(&id).await, Arc::<Mutex<Vec<String>>>::default());
        f.agents
            .listen_for_test(&id, Arc::clone(&notes))
            .await
            .unwrap();
        let sleeping = {
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.agents.sleep_for_test(&id).await })
        };
        until_file(&f.dir.path().join("asked")).await;
        let mut waking = if message {
            let refused = f.agents.inbox_write(&id, &[note()]).await;
            assert_eq!(refused, Err(contracts::agent::Inbox::Missing));
            let (f, id) = (Arc::clone(&f), id.clone());
            tokio::spawn(async move { f.call("agent.resume", json!({"id": id})).await })
        } else {
            steer(&f, &id, "carry on")
        };
        let early = tokio::time::timeout(Duration::from_millis(100), &mut waking).await;
        assert!(early.is_err());
        assert_eq!(f.attempt(&id).await, old);
        assert_eq!(read(&typed(&f)), "");

        std::fs::write(f.dir.path().join("go"), "").unwrap();
        sleeping.await.unwrap().unwrap();
        acknowledged(&f, &id, &old, 3).await;
        f.agents
            .listen_for_test(&id, Arc::clone(&notes))
            .await
            .unwrap();
        let expected = paste("carry on");
        if message {
            waking.await.unwrap().unwrap();
            f.agents.inbox_write(&id, &[note()]).await.unwrap();
            until_holds("the Message", || !notes.lock().unwrap().is_empty()).await;
            assert_eq!(notes.lock().unwrap().len(), 1);
            assert_eq!(read(&typed(&f)), "");
        } else {
            until_typed(&f, expected.len()).await;
            signal(&f, &id, "UserPromptSubmit").await;
            waking.await.unwrap().unwrap();
            assert_eq!(read(&typed(&f)), expected);
            assert!(notes.lock().unwrap().is_empty());
        }
        assert_eq!(launches(&f), 3);
    }
}

fn note() -> agents::claude_code::inbox::Entry {
    agents::claude_code::inbox::Entry {
        id: 1,
        kind: contracts::message::MessageKind::Note,
        from: contracts::Actor::daemon().id,
        text: "carry on".into(),
        one_line: true,
    }
}
