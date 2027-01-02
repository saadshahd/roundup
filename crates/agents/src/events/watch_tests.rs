use std::sync::Arc;

use contracts::agent::{NodeKind, Ordinal};
use contracts::{Actor, Kind};
use rpc::Module;
use serde_json::json;

use crate::agent::Runs;
use crate::tests::*;
use crate::{Observation, Run, Slot};

#[tokio::test]
async fn sp8684e_observing_an_unknown_agent_starts_no_watcher() {
    let (dir, bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let path = dir.path().join("t.jsonl");
    std::fs::write(&path, "").unwrap();
    shared
        .events
        .inbox
        .observer
        .set(Arc::new(|_, _| {}))
        .ok()
        .unwrap();
    let agents = owner_agents(Arc::clone(&shared), dir.path());
    let ctx = rpc::Ctx {
        actor: contracts::Actor::user(),
        bus,
        touches: Arc::new(provenance::Touches::in_memory().unwrap()),
    };
    let entries = || std::fs::read_dir(dir.path()).unwrap().count();
    let before = entries();

    let Err(err) = agents
        .call_reply(
            &ctx,
            "agent.signal",
            json!({"id":"999","attempt":"1","payload":{"hook_event_name":"PostToolUse","transcript_path":path}}),
        )
        .await
    else {
        panic!("observe answered an unknown Agent")
    };

    assert_eq!(err.code, rpc::code::NOT_FOUND);
    assert!(shared.events.inbox.watches.lock().unwrap().is_empty());
    assert!(shared.events.inbox.transcripts.lock().unwrap().is_empty());
    assert_eq!(entries(), before);
}

#[tokio::test]
async fn a8686d_a_removed_agent_keeps_no_transcript_watch() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let inbox = &shared.events.inbox;
    inbox.observer.set(Arc::new(|_, _| {})).ok().unwrap();
    let lone = running_agent(&shared, None);
    let ws = shared
        .rail()
        .insert(NodeKind::Workstream, "w", None, None)
        .unwrap()
        .base
        .id;
    shared
        .rail()
        .allocate_attempt(crate::rail::agent_id(&ws).unwrap())
        .unwrap();
    shared
        .runs()
        .put(&ws, Slot::Running(Run::fixture(Arc::new(|| 0), true)));
    let child = running_agent(&shared, Some(&ws));
    shared
        .observe(
            Actor::daemon(),
            &child,
            "1",
            Observation::Signal(json!({"hook_event_name": "SessionEnd"})),
        )
        .unwrap();
    for id in [&lone, &ws, &child] {
        let path = dir.path().join(format!("{id}.jsonl"));
        std::fs::write(&path, "").unwrap();
        inbox.scan(id, &json!({"transcript_path": path}));
    }
    assert_eq!(inbox.watches.lock().unwrap().len(), 3);

    shared.remove(Actor::user(), &lone).await.unwrap();
    let removal = shared.remove_workstream(Actor::user(), &ws).await.unwrap();

    assert!(removal.removed.iter().any(|item| item.id == child));
    assert!(inbox.watches.lock().unwrap().is_empty());
    assert!(inbox.transcripts.lock().unwrap().is_empty());
}

#[tokio::test]
async fn tg20_a_claude_code_conversation_ends_where_its_hooks_say() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    shared
        .rail()
        .save_conversation(crate::rail::agent_id(&id).unwrap(), "c-1", "/p")
        .unwrap();
    let path = dir.path().join("c-1.jsonl");
    std::fs::write(&path, "{}\n").unwrap();
    shared
        .events
        .inbox
        .scan(&id, &json!({"transcript_path": path}));

    let end = owner_agents(Arc::clone(&shared), dir.path())
        .transcript_end(&id)
        .await
        .unwrap();

    assert_eq!((end.path.as_str(), end.bytes), (path.to_str().unwrap(), 3));
}

#[tokio::test]
async fn ca12_a_failed_subagent_is_closed_without_its_stop_hook() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let fold = crate::agent::Fold::new(crate::codex::starting(|| 0));
    let attempt = Ordinal::parse("1").unwrap();
    let run = Run::reattached(fold, attempt, "1".into(), "/".into(), true, false);
    shared.runs().put(&id, Slot::Running(run));
    let observe = |observation| {
        shared
            .observe(Actor::daemon(), &id, "1", observation)
            .unwrap()
    };
    let rollout = dir.path().join("rollout.jsonl");
    let event = |kind: &str| {
        json!({"type": "event_msg", "payload": {"type": kind, "turn_id": "t"}}).to_string() + "\n"
    };
    std::fs::write(&rollout, event("task_started")).unwrap();
    observe(Observation::Signal(crate::codex::cut(&json!({
        "hook_event_name": "SubagentStart", "turn_id": "t", "agent_id": "a",
        "transcript_path": rollout,
    }))));
    observe(Observation::Program {
        status: contracts::Status {
            kind: Kind::Done,
            label: "done".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        },
        blocked: None,
    });
    let kind_after_a_read = || async {
        let open = shared.open_agents(&id);
        shared
            .close_ended(&id, "1", open, crate::codex::agent_over)
            .await;
        shared.runs().slot(&id).and_then(|slot| match slot {
            Slot::Running(run) => run.view().status.as_ref().map(|status| status.kind),
            _ => None,
        })
    };
    assert_eq!(kind_after_a_read().await, Some(Kind::Working));

    std::fs::write(&rollout, event("task_started") + &event("task_complete")).unwrap();

    assert_eq!(kind_after_a_read().await, Some(Kind::Done));
    assert!(shared.open_agents(&id).is_empty());
}

#[test]
fn tr8929h_a_rescan_after_a_write_reads_only_what_the_transcript_gained() {
    use crate::events::InboxState;
    use std::io::Write;
    use std::sync::Mutex;
    let dir = tempfile::tempdir().unwrap();
    let state = Arc::new(InboxState::default());
    let receipts = Arc::new(Mutex::new(Vec::new()));
    let output = Arc::clone(&receipts);
    state
        .observer
        .set(Arc::new(move |_, ids| {
            output.lock().unwrap().extend_from_slice(ids)
        }))
        .ok()
        .unwrap();
    let path = dir.path().join("a.jsonl");
    let receipt = |id: u32| {
        format!(
            "{{\"origin\":{{\"kind\":\"peer\",\"msg_id\":\"00000000-0000-4000-8000-{id:012}\"}}}}\n"
        )
    };
    std::fs::write(&path, receipt(7)).unwrap();
    state.scan("a", &json!({"transcript_path":path}));
    assert_eq!(state.read_to("a"), receipt(7).len() as u64);
    let quiet = dir.path().join("quiet.jsonl");
    std::fs::write(&quiet, "").unwrap();
    let idle =
        crate::file_stream::shared().register(&quiet, crate::file_stream::Scope::File, |_| {});
    state.watches.lock().unwrap().insert("a".to_owned(), idle);

    let written_at = state.read_to("a");
    std::fs::OpenOptions::new()
        .append(true)
        .open(&path)
        .unwrap()
        .write_all(receipt(8).as_bytes())
        .unwrap();
    state.rescan("a", written_at);

    assert_eq!(*receipts.lock().unwrap(), [7, 8]);
    assert_eq!(
        state.read_to("a"),
        (receipt(7).len() + receipt(8).len()) as u64
    );
}
#[tokio::test]
async fn ga11485a_a_session_end_signal_for_an_ended_run_answers_null_and_changes_nothing() {
    let watched = Watched::named();
    {
        let mut runs = watched.shared.runs();
        let Some(Slot::Running(run)) = runs.slot_mut("7013") else {
            panic!("Running")
        };
        run.exit();
    }
    let view = |watched: &Watched| {
        let runs = watched.shared.runs();
        let Some(Slot::Running(run)) = runs.slot("7013") else {
            panic!("Running")
        };
        assert!(run.ended());
        format!("{:?}", run.view().status)
    };
    let before = view(&watched);
    let reply = watched
        .shared
        .observe(
            Actor::daemon(),
            "7013",
            "1",
            Observation::Signal(json!({"hook_event_name":"SessionEnd","reason":"other"})),
        )
        .unwrap();
    assert_eq!(reply, None);
    assert_eq!(view(&watched), before);
    let err = watched
        .shared
        .observe(Actor::daemon(), "7013", "1", Observation::Tick)
        .unwrap_err();
    assert!(format!("{err:?}").contains("has ended"), "{err:?}");
}
