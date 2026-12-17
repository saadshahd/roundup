use super::tests::{fold, kind, recorded, signal};
use crate::Observation;
use contracts::{Kind, Status};

fn idle_report() -> Observation {
    Observation::Program {
        status: Status {
            kind: Kind::Idle,
            label: "idle".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        },
        blocked: None,
    }
}

#[test]
fn ay20_an_idle_terminal_after_an_interrupt_escape_makes_the_agy_agent_idle() {
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    adapter.observe(Observation::Interrupted);
    assert_eq!(kind(&adapter.observe(idle_report())), Some(Kind::Idle));
    assert_eq!(
        kind(&signal(&mut adapter, recorded("PreInvocation"))),
        Some(Kind::Working)
    );
}

#[test]
fn ay20_an_idle_report_without_an_interrupt_leaves_a_working_agy_agent_working() {
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    assert!(adapter.observe(idle_report()).changed.is_none());
}
