use std::sync::Arc;

use contracts::terminal::ExitedEvent;
use contracts::{Actor, EventData, Kind};
use serde_json::json;

use crate::agent::Runs;
use crate::tests::*;
use crate::{Observation, Slot};

#[test]
fn ts23_a_stop_whose_count_the_store_refuses_is_still_told() {
    let (dir, bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let signal = |name: &str| {
        shared.observe(
            Actor::daemon(),
            &id,
            "1",
            Observation::Signal(json!({"hook_event_name": name})),
        )
    };
    signal("UserPromptSubmit").unwrap();
    let db = rusqlite::Connection::open(dir.path().join("agents.db")).unwrap();
    db.execute_batch("CREATE TRIGGER full BEFORE UPDATE OF finished ON nodes BEGIN SELECT RAISE(ABORT,'disk full'); END;")
        .unwrap();
    let mut events = bus.subscribe();

    signal("Stop").unwrap_err();

    let idle = std::iter::from_fn(|| events.try_recv().ok()).any(
        |event| matches!(&event.data, EventData::AgentStatus(told) if told.status.kind == Kind::Idle),
    );
    assert!(idle, "the Stop was applied and no event told it");

    db.execute_batch("DROP TRIGGER full").unwrap();
    signal("Stop").unwrap();
    let agent = crate::rail::agent_id(&id).unwrap();
    assert_eq!(shared.rail().finished(agent).unwrap(), 1);
}

#[tokio::test(start_paused = true)]
async fn ts23a_a_full_disk_does_not_end_the_watch_of_an_agent() {
    let mut watched = Watched::named().working();
    let db = crate::tests::refuse_rail_writes(watched._dir.path());
    let (terminal, terminal_events) = tokio::sync::broadcast::channel(16);
    watched.terminal = terminal;
    let watcher = tokio::spawn(crate::watch(
        Arc::clone(&watched.shared),
        "7013".into(),
        contracts::agent::Ordinal::parse("1").unwrap(),
        terminal_events,
    ));
    watched.star();
    while watched.next_kind().await != Kind::Idle {}
    tokio::time::sleep(HOLD).await;
    db.execute_batch("DROP TRIGGER fail_write").unwrap();

    watched.send(EventData::TerminalExited(ExitedEvent {
        id: "1".into(),
        code: Some(1),
    }));

    tokio::time::timeout(PATIENCE, watcher)
        .await
        .expect("the watch ends with the program")
        .unwrap();
    let runs = watched.shared.runs();
    let Some(Slot::Running(run)) = runs.slot("7013") else {
        panic!("the Agent has no run");
    };
    assert!(run.ended(), "the program ended and the Agent still works");
}
