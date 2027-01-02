use super::tests::{rail, sources, status};
use super::*;

#[test]
fn a5482e_a_child_done_again_with_new_last_words_is_told_again() {
    for agent_parent in [false, true] {
        let mut nodes = rail();
        if agent_parent {
            nodes[0].role = contracts::agent::Role::Agent(Default::default());
        }
        let attempt = nodes[1].attempt().unwrap();
        let seen = Seen::default();
        seen.baseline(&sources(&nodes, &[], &[], &[]));
        let mut turn = |kind: Kind, turn: u32, text: &str| -> Vec<String> {
            nodes[1].door_mut().unwrap().status = Some(status(kind, ""));
            let mut from = sources(&nodes, &[], &[], &[]);
            from.completed.insert(
                "a".into(),
                (format!("{attempt}:{turn}"), 10, 20, text.into()),
            );
            let pushes = seen.changed(&from);
            pushes.into_iter().map(|push| push.entry.last).collect()
        };
        assert_eq!(
            turn(Kind::Done, 1, "Part one is ready"),
            ["Part one is ready"]
        );
        turn(Kind::Working, 1, "Part one is ready");
        assert_eq!(
            turn(Kind::Done, 2, "Part two is ready"),
            ["Part two is ready"]
        );
        assert!(turn(Kind::Done, 2, "Part two is ready").is_empty());
        assert_eq!(
            turn(Kind::Done, 3, "Part three is ready"),
            ["Part three is ready"]
        );
    }
}
