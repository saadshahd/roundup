use super::tests::{rail, status};
use super::*;
use contracts::{Kind, Status};
use std::collections::{HashMap, HashSet};

#[test]
fn sc12023c_a_child_whose_first_prompt_is_undelivered_does_not_hold_the_settle() {
    let mut nodes = rail();
    nodes[1].door_mut().unwrap().status = Some(Status {
        finished: "1".into(),
        ..status(Kind::Done, "done")
    });
    let door = nodes[2].door_mut().unwrap();
    door.status = Some(status(Kind::Idle, "idle"));
    door.terminal_id = Some("t".into());
    let undelivered = HashMap::from([("b".to_owned(), "no receipt".to_owned())]);
    let build = |nodes: &[contracts::agent::RailNode], undelivered: &HashMap<String, String>| {
        DigestState::build(InitialInputs {
            nodes,
            todos: &[],
            pads: &[],
            touches: &[],
            messages: &[],
            completed: HashMap::new(),
            undelivered: undelivered.clone(),
            stalled: HashSet::new(),
            compactions: HashMap::new(),
            project_key: String::new(),
        })
    };

    let mut state = build(&nodes, &HashMap::new());
    assert!(state.door_has_busy_child("m"), "its first turn may start");
    state.replace_undelivered(undelivered.clone());
    assert!(!state.door_has_busy_child("m"));
    assert_eq!(state, build(&nodes, &undelivered));

    nodes[2].door_mut().unwrap().status = Some(status(Kind::Working, "working"));
    assert!(
        build(&nodes, &undelivered).door_has_busy_child("m"),
        "a late start holds the settle"
    );
}
