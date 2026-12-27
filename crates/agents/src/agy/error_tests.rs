use super::tests::{kind, recorded, signal};
use crate::{AgentAdapter, Folded, Observation};
use contracts::{Kind, Status};

fn fold() -> Box<dyn AgentAdapter + Send> {
    super::tests::fold()
}

fn program(adapter: &mut Box<dyn AgentAdapter + Send>, kind: Kind, label: &str) -> Folded {
    adapter.observe(Observation::Program {
        status: Status {
            kind,
            label: label.into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        },
        blocked: None,
    })
}

#[test]
fn ay27_a_terminal_error_while_working_is_error_until_the_next_turn() {
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    let folded = program(&mut adapter, Kind::Error, "model not found");
    assert_eq!(
        folded.changed.map(|s| (s.kind, s.label)),
        Some((Kind::Error, "model not found".into()))
    );
    assert_eq!(
        kind(&signal(&mut adapter, recorded("PreInvocation"))),
        Some(Kind::Working)
    );
    let mut idle = fold();
    assert!(program(&mut idle, Kind::Error, "x").changed.is_none());
}
