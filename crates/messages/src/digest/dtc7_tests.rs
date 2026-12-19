use super::tests::{rail, sources, status};
use super::*;
use contracts::Kind;

fn removed_working_child(hold: bool, label: &str, kind: Kind) -> Vec<Push> {
    let seen = Seen::default();
    seen.hold_working_digests(hold);
    let none: Vec<TodoRow> = vec![];
    let mut nodes = rail();
    nodes[1].door_mut().unwrap().status = Some(status(kind, label));
    seen.baseline(&sources(&nodes, &none, &[], &[]));
    nodes.remove(1);
    seen.changed(&sources(&nodes, &none, &[], &[]))
}

#[test]
fn dtc7_a_farewell_digest_of_a_working_child_is_quiet_only_with_the_setting_on() {
    let on = removed_working_child(true, "reading", Kind::Working);
    assert_eq!(on.len(), 1);
    assert!(!on[0].waking);
    let off = removed_working_child(false, "reading", Kind::Working);
    assert!(off[0].waking);
}

#[test]
fn dtc7_a_farewell_digest_naming_a_child_that_is_not_working_still_wakes() {
    for kind in [Kind::Blocked, Kind::NeedsYou, Kind::Idle] {
        let pushes = removed_working_child(true, "stuck", kind);
        assert_eq!(pushes.len(), 1);
        assert!(pushes[0].waking);
    }
}

#[test]
fn dtc7_the_hold_ignores_the_note_text() {
    for label in ["reading the tests", "error: needs you, please wake now"] {
        let pushes = removed_working_child(true, label, Kind::Working);
        assert!(!pushes[0].waking, "{label}");
    }
}

#[test]
fn dtc7_a_child_that_flipped_to_working_unannounced_is_kept_back_when_it_leaves() {
    let seen = Seen::default();
    seen.hold_working_digests(true);
    let none: Vec<TodoRow> = vec![];
    let mut nodes = rail();
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Idle, "reading"));
    seen.baseline(&sources(&nodes, &none, &[], &[]));
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Working, "reading"));
    seen.changed(&sources(&nodes, &none, &[], &[]));
    nodes.remove(1);
    let pushes = seen.changed(&sources(&nodes, &none, &[], &[]));
    assert_eq!(pushes.len(), 1);
    assert!(!pushes[0].waking);
}
