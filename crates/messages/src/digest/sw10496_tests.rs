use super::tests::{rail, sources, status};
use super::*;

#[test]
fn sw10496a_a_starting_node_is_never_told_as_working() {
    let mut nodes = rail();
    let attempt = nodes[1].attempt().unwrap();
    nodes[1] = crate::tests::edit(nodes[1].clone(), |door| {
        door.status = Some(status(Kind::Working, "starting"));
    });
    let seen = Seen::default();
    let mut from = sources(&nodes, &[], &[], &[]);
    seen.baseline(&from);
    from.completed
        .insert("a".into(), (format!("{attempt}:1"), 10, 20, "done".into()));
    assert!(seen.changed(&from).is_empty());
}
