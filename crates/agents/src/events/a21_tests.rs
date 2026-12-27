use std::sync::Arc;

use contracts::{Actor, Kind};
use serde_json::json;

use crate::Observation;
use crate::tests::*;

#[test]
fn a21_a_signal_naming_the_saved_conversation_needs_no_write() {
    let (dir, _, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = running_agent(&shared, None);
    let start = |source: &str| {
        shared.observe(
            Actor::daemon(),
            &id,
            "1",
            Observation::Signal(json!({
                "hook_event_name":"SessionStart",
                "session_id":"11111111-1111-1111-1111-111111111111",
                "source":source,
            })),
        )
    };
    start("startup").unwrap();
    let _db = refuse_rail_writes(dir.path());

    start("resume").unwrap();
    assert_ne!(
        shared.node(&id).unwrap().status().unwrap().kind,
        Kind::Error
    );
}
