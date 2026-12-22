use super::tests::{rail, sources, status};
use super::*;
use contracts::Kind;

fn ended_entry_last(reply: Option<&str>) -> String {
    let seen = Seen::default();
    let mut nodes = rail();
    nodes[1].door_mut().unwrap().attempt = Some(contracts::agent::Ordinal::parse("1").unwrap());
    seen.baseline(&sources(&nodes, &[], &[], &[]));
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Done, "done"));
    let mut from = sources(&nodes, &[], &[], &[]);
    if let Some(reply) = reply {
        from.completed
            .insert("a".into(), ("1:1".into(), 10, 20, reply.into()));
    }
    let pushes = seen.changed(&from);
    assert_eq!(pushes.len(), 1);
    pushes[0].entry.last.clone()
}

#[test]
fn dsg4_an_ended_child_with_a_final_reply_shows_its_first_line() {
    assert_eq!(
        ended_entry_last(Some("Ten findings fixed\nthen details")),
        "Ten findings fixed"
    );
}

#[test]
fn dsg4_no_message_and_no_reply_still_says_ended_with_no_finding() {
    assert_eq!(ended_entry_last(None), "ended with no finding");
}
