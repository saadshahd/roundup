use super::*;
use crate::Observation;
use contracts::Kind;
use std::ffi::OsString;
use std::path::Path;

fn fold() -> Box<dyn crate::AgentAdapter + Send> {
    starting(|| 1).0
}

fn kind(folded: &crate::Folded) -> Option<Kind> {
    folded.changed.as_ref().map(|status| status.kind)
}

#[test]
fn oa12_a_connection_lost_screen_reads_error_and_a_normal_screen_does_not() {
    let mut adapter = fold();
    let screen = |text: &str| Observation::Screen(vec!["> hi".into(), text.into()]);
    assert_eq!(kind(&adapter.observe(screen("Ready"))), None);
    let folded = adapter.observe(screen("  Connection lost. Reconnecting to the server"));
    assert_eq!(kind(&folded), Some(Kind::Error));
    assert_eq!(
        folded.changed.map(|status| status.label),
        Some("Lost the OpenCode server".into())
    );
    assert!(folded.view.reads_screen);
}

fn store_with(
    table: &str,
    rows: &[(&str, &str, i64)],
) -> (tempfile::TempDir, impl Fn(&str) -> Option<OsString>) {
    let home = tempfile::tempdir().unwrap();
    let dir = home.path().join("opencode");
    std::fs::create_dir_all(&dir).unwrap();
    let db = rusqlite::Connection::open(dir.join("opencode.db")).unwrap();
    db.execute(
        &format!("CREATE TABLE {table} (id TEXT, directory TEXT, time_updated INTEGER)"),
        [],
    )
    .unwrap();
    for (id, directory, at) in rows {
        db.execute(
            &format!("INSERT INTO {table} VALUES (?1, ?2, ?3)"),
            rusqlite::params![id, directory, at],
        )
        .unwrap();
    }
    let data = home.path().as_os_str().to_owned();
    (home, move |name: &str| {
        (name == "XDG_DATA_HOME").then(|| data.clone())
    })
}

#[test]
fn rd11831d_only_a_session_that_opencode_holds_can_be_resumed() {
    for table in ["session_v2", "session"] {
        let (_home, var) = store_with(table, &[("ses_one", "/w/a", 1)]);
        assert_eq!(has_session(&var, "ses_one"), Some(true), "{table}");
        assert_eq!(has_session(&var, "ses_two"), Some(false), "{table}");
    }
    let (home, var) = store_with("other", &[]);
    assert_eq!(has_session(&var, "ses_one"), None);
    std::fs::remove_file(home.path().join("opencode/opencode.db")).unwrap();
    assert_eq!(has_session(&var, "ses_one"), Some(false));
}

#[test]
fn oa13_an_adopted_agent_with_no_hook_yet_takes_its_session_from_the_store_read_only() {
    let (_home, var) = store_with(
        "session_v2",
        &[
            ("ses_old", "/w/a", 1),
            ("ses_new", "/w/a", 2),
            ("ses_other", "/w/b", 3),
            ("bogus", "/w/c", 4),
        ],
    );
    assert_eq!(
        store::session_of(&var, Path::new("/w/a")).as_deref(),
        Some("ses_new")
    );
    assert_eq!(store::session_of(&var, Path::new("/w/c")), None);
    assert_eq!(store::session_of(&var, Path::new("/w/none")), None);
}

#[test]
fn oa13_a_missing_store_leaves_no_conversation_and_resume_refuses() {
    let home = tempfile::tempdir().unwrap();
    let data = home.path().as_os_str().to_owned();
    let var = move |name: &str| (name == "XDG_DATA_HOME").then(|| data.clone());
    assert_eq!(store::session_of(&var, Path::new("/w/a")), None);
    assert_eq!(store::session_of(&|_: &str| None, Path::new("/w/a")), None);
}

#[test]
fn op7_the_store_tells_a_waiting_message_from_a_read_one() {
    let (home, var) = store_with("session_v2", &[]);
    let db = rusqlite::Connection::open(home.path().join("opencode/opencode.db")).unwrap();
    db.execute_batch(
        "CREATE TABLE session_inbox (id TEXT); CREATE TABLE session_message (id TEXT);
         INSERT INTO session_inbox VALUES ('msg_rup_abc_3');
         INSERT INTO session_message VALUES ('msg_rup_abc_2');",
    )
    .unwrap();
    let stored = |session, message| super::store::stored(&var, session, message);
    assert_eq!(stored("ses_abc", 2), Some(crate::Stored::Read));
    assert_eq!(stored("ses_abc", 3), Some(crate::Stored::Waiting));
    assert_eq!(stored("ses_abc", 4), None);
    assert_eq!(stored("ses_other", 3), None);

    let waits = |session| super::store::queue_waits(&var, session);
    assert!(waits("ses_abc"));
    assert!(!waits("ses_ab"));
    db.execute_batch("DELETE FROM session_inbox").unwrap();
    assert!(!waits("ses_abc"));
}
