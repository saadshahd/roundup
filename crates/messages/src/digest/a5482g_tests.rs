use super::tests::{rail, status};
use super::*;
use std::collections::{HashMap, HashSet};

fn state(kind: Kind, turn: u32, reply: &str, report: Option<&str>) -> DigestState {
    let mut nodes = rail();
    let attempt = nodes[1].attempt().unwrap();
    nodes[1].door_mut().unwrap().status = Some(status(kind, "exited 1"));
    let completed = (format!("{attempt}:{turn}"), 10, 20, reply.to_owned());
    let mut state = DigestState::build(InitialInputs {
        nodes: &nodes,
        todos: &[],
        pads: &[],
        touches: &[],
        messages: &[],
        completed: HashMap::from([("a".to_owned(), completed)]),
        undelivered: HashMap::new(),
        stalled: HashSet::new(),
        compactions: HashMap::new(),
        project_key: String::new(),
    });
    state.set_report(
        "a",
        report.map(|id| Reported {
            id: id.to_owned(),
            attempt: attempt.to_string(),
            result: "The outer part is ready.".to_owned(),
        }),
    );
    state
}

#[test]
fn a5482g_an_accepted_report_is_told_once_with_the_next_note() {
    let seen = Seen::default();
    seen.baseline_state(&state(Kind::Working, 1, "", None));
    let told = |state: DigestState| {
        let pushes = seen.changed_state(&state).into_iter();
        pushes.map(|push| push.entry.last).collect::<Vec<_>>()
    };
    let report = Some("1");
    assert_eq!(
        told(state(Kind::Idle, 2, "Done.", report)),
        ["The outer part is ready. (then: Done.)"]
    );
    assert_eq!(
        told(state(Kind::Idle, 3, "All well.", report)),
        ["All well."]
    );
    assert_eq!(
        told(state(Kind::Idle, 3, "All well.", Some("2"))),
        ["The outer part is ready. (then: All well.)"]
    );

    let failed = state(Kind::Error, 3, "All well.", Some("3"));
    assert!(
        told(failed.clone()).is_empty(),
        "the attention note tells it"
    );
    assert!(seen.has_unheard_report("m", "a", &failed));
    let note = seen.entry_of_state("a", &failed, true).unwrap();
    assert!(note.last.starts_with("The outer part is ready. (then: "));
    assert!(!seen.has_unheard_report("m", "a", &failed));
}

#[test]
fn dtc2a_an_entry_holds_an_answer_only_while_it_is_news() {
    let seen = Seen::default();
    seen.baseline_state(&state(Kind::Working, 1, "", None));
    let first = state(Kind::Idle, 2, "The outer part is ready.", None);
    let pushes = seen.changed_state(&first);
    assert!(pushes[0].entry.answered);
    assert_eq!(pushes[0].entry.last, "The outer part is ready.");
    let again = seen.entry_of_state("a", &first, false).unwrap();
    assert!(!again.answered, "the parent was told");

    let mut stuck = state(Kind::Idle, 3, "All well.", None);
    stuck.replace_undelivered(HashMap::from([("a".to_owned(), "no answer".to_owned())]));
    let entry = &seen.changed_state(&stuck)[0].entry;
    assert_eq!(entry.earlier, ["All well."]);
    assert_eq!(entry.last, "order not delivered: no answer");
}

thread_local! {
    static OTHER_WRITER: std::cell::RefCell<Option<rusqlite::Connection>> = Default::default();
}

fn other_writer_commits(_: i32) -> bool {
    OTHER_WRITER.take().is_some_and(|other| {
        other.execute_batch("COMMIT").unwrap();
        true
    })
}

#[test]
fn dtc2a_an_update_is_kept_while_another_part_of_the_daemon_writes() {
    let dir = tempfile::tempdir().unwrap();
    let seen = Seen::open(dir.path()).unwrap();
    seen.baseline_state(&state(Kind::Working, 1, "", None));
    let other = storage::connect(dir.path()).unwrap();
    let writes =
        "BEGIN IMMEDIATE; INSERT INTO pad_cursors (door, child, newest) VALUES ('m', 'b', 1)";
    other.execute_batch(writes).unwrap();
    OTHER_WRITER.set(Some(other));
    let book = seen.book();
    let db = book.told.db.as_ref().unwrap();
    db.busy_handler(Some(other_writer_commits)).unwrap();
    drop(book);

    let pushes = seen.changed_state(&state(Kind::Idle, 2, "The outer part is ready.", None));

    assert_eq!(pushes.len(), 1);
    assert_eq!(seen.intents()[0].entry.last, "The outer part is ready.");
}
