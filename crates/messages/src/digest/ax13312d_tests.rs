use super::tests::{rail, sent, sources, status};
use super::*;
use contracts::Kind;
use contracts::message::MessageKind;

fn question(id: u32, body: &str) -> Message {
    Message {
        kind: MessageKind::Question,
        ..sent(id, "a", "m", body)
    }
}

#[test]
fn ax13312d_a_told_question_is_not_written_again() {
    let seen = Seen::default();
    let none: Vec<TodoRow> = vec![];
    let mut nodes = rail();
    seen.baseline(&sources(&nodes, &none, &[], &[]));
    let asked = [question(5, "which branch?")];
    nodes[1].door_mut().unwrap().status = Some(status(Kind::NeedsYou, "which branch?"));
    let first = seen.changed(&sources(&nodes, &none, &[], &asked));
    assert!(first.is_empty());
    let again = seen.changed(&sources(&nodes, &none, &[], &asked));
    assert!(again.is_empty());
    nodes[1].door_mut().unwrap().status = Some(status(Kind::NeedsYou, "which branch?!"));
    assert!(seen.changed(&sources(&nodes, &none, &[], &asked)).is_empty());
}
