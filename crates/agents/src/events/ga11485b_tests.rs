use std::sync::Arc;

use contracts::Actor;
use serde_json::json;

use crate::Observation;
use crate::tests::*;

#[test]
fn ga11485b_a_late_signal_names_the_conversation_of_an_ended_agent() {
    let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
    let id = shared
        .rail()
        .insert(contracts::agent::NodeKind::Agent, "Dave", None, None)
        .unwrap()
        .base
        .id;
    let agent = crate::rail::agent_id(&id).unwrap();
    for _ in 0..2 {
        shared.rail().allocate_attempt(agent).unwrap();
    }
    let signal = |attempt: &str, conversation: &str| {
        let payload = json!({"hook_event_name": "SessionStart", "session_id": conversation, "source": "startup"});
        shared.observe(Actor::daemon(), &id, attempt, Observation::Signal(payload))
    };
    let [earlier, last, other] =
        ["1", "2", "3"].map(|n| n.repeat(8) + "-0000-4000-8000-000000000000");
    let named = || shared.rail().conversation(agent).unwrap().map(|(id, _)| id);

    assert_eq!(
        signal("1", &earlier).unwrap_err().code,
        rpc::code::NOT_FOUND
    );
    assert_eq!(named(), None);
    assert_eq!(signal("2", &last).unwrap(), None);
    assert_eq!(named(), Some(last.clone()));
    assert_eq!(signal("2", &other).unwrap_err().code, rpc::code::NOT_FOUND);
    assert_eq!(named(), Some(last.clone()));
}
