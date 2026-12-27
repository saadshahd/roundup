use std::sync::Arc;

use contracts::{Actor, EventData, Kind};
use serde_json::json;

use crate::Observation;
use crate::tests::*;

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
