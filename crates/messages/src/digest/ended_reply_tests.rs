use super::tests::{rail, sent, sources, status};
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

fn working_entry_last(turns: &[(&str, i64, &str)], question_at: Option<i64>) -> String {
    let mut nodes = rail();
    nodes[1].door_mut().unwrap().attempt = Some(contracts::agent::Ordinal::parse("1").unwrap());
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Working, "working"));
    let mut messages = Vec::new();
    if let Some(at) = question_at {
        let mut question = super::tests::sent(1, "a", "elsewhere", "question");
        question.kind = contracts::message::MessageKind::Question;
        question.at = at;
        messages.push(question);
    }
    let mut from = sources(&nodes, &[], &[], &messages);
    for (turn, started, text) in turns {
        from.completed.insert(
            "a".into(),
            ((*turn).into(), *started, *started + 10, (*text).into()),
        );
    }
    Seen::default().entry_of("a", &from, false).unwrap().last
}

#[test]
fn dsg4_a_later_turns_report_replaces_the_earlier_one() {
    assert_eq!(
        working_entry_last(&[("1:1", 10, "First report")], None),
        "First report"
    );
    assert_eq!(
        working_entry_last(
            &[("1:1", 10, "First report"), ("1:2", 40, "Second report")],
            None
        ),
        "Second report"
    );
}

#[test]
fn dsg4_a_question_after_the_report_still_wins() {
    assert_eq!(
        working_entry_last(&[("1:1", 10, "First report")], Some(30)),
        "working"
    );
}

#[test]
fn dtc5_an_end_note_repeating_a_sent_report_is_not_written() {
    let seen = Seen::default();
    let mut nodes = rail();
    nodes[1].door_mut().unwrap().attempt = Some(contracts::agent::Ordinal::parse("1").unwrap());
    seen.baseline(&sources(&nodes, &[], &[], &[]));
    nodes[1].door_mut().unwrap().status = Some(status(Kind::Done, "done"));
    let report = [sent(1, "a", "m", "report of job0")];
    let pushes = seen.changed(&sources(&nodes, &[], &[], &report));
    assert!(pushes.is_empty(), "{}", pushes[0].entry.last);
}
