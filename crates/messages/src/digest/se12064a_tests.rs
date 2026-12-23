use super::tests::{rail, status};
use super::*;
use contracts::{Kind, Status};
use std::collections::{HashMap, HashSet};

#[test]
fn se12064a_an_errored_child_with_an_open_terminal_does_not_hold_the_settle() {
    let build = |a: Status, b: Status| {
        let mut nodes = rail();
        nodes[1].door_mut().unwrap().status = Some(a);
        let door = nodes[2].door_mut().unwrap();
        door.status = Some(b);
        door.terminal_id = Some("t".into());
        DigestState::build(InitialInputs {
            nodes: &nodes,
            todos: &[],
            pads: &[],
            touches: &[],
            messages: &[],
            completed: HashMap::new(),
            undelivered: HashMap::new(),
            stalled: HashSet::new(),
            compactions: HashMap::new(),
            project_key: String::new(),
        })
    };
    let finished = Status {
        finished: "1".into(),
        ..status(Kind::Done, "done")
    };
    let errored = status(Kind::Error, "error");
    assert_eq!(errored.finished, "0");
    let state = build(finished.clone(), errored);
    assert!(!state.node("b").unwrap().is_end());
    assert!(state.door_has_finished_child("m"));
    assert!(!state.door_has_busy_child("m"));
    let state = build(finished, status(Kind::Working, "starting"));
    assert!(state.door_has_busy_child("m"));
}
