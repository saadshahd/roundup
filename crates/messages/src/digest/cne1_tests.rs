use super::tests::{rail, sources, status};
use super::*;
use contracts::Kind;

#[test]
fn cne1_the_digest_line_for_an_ended_child_names_its_continuation() {
    let seen = Seen::default();
    let none: Vec<TodoRow> = vec![];
    let mut nodes = rail();
    let mut next = nodes[2].clone();
    next.base.id = "c".into();
    next.base.name = "Continues a-name".into();
    nodes.push(next);
    seen.baseline(&sources(&nodes, &none, &[], &[]));
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Done, "finished"));
    let pushes = seen.changed(&sources(&nodes, &none, &[], &[]));
    assert_eq!(pushes.len(), 1);
    assert_eq!(
        pushes[0].entry.last,
        "ended with no finding continued by Continues a-name (c)"
    );

    let seen = Seen::default();
    nodes.pop();
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Working, "reading"));
    seen.baseline(&sources(&nodes, &none, &[], &[]));
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Done, "finished"));
    let pushes = seen.changed(&sources(&nodes, &none, &[], &[]));
    assert_eq!(pushes[0].entry.last, "ended with no finding");
}
