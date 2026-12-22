#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "support/in_process.rs"]
mod in_process;

use in_process::launcher;

fn daemon(dir: &std::path::Path) -> rupd::Daemon {
    rupd::test_support::daemon_with_clock(dir, &dir.join("data"), launcher(dir, ""), || 1).0
}

#[test]
fn rah2_a_replacement_reports_with_its_predecessors_first_key() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "k1", "done").unwrap();
    report(&daemon, "b", "1", "k1", "done").unwrap();
    report(&daemon, "b", "1", "k1", "done").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 1);
    assert_eq!(rupd::test_support::reports_of(&daemon, "b"), 1);
}

#[test]
fn rah2_a_replacements_own_key_reused_with_other_bytes_is_refused() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "k1", "done").unwrap();
    report(&daemon, "b", "1", "k1", "done").unwrap();
    let refused = report(&daemon, "b", "1", "k1", "other").unwrap_err();
    assert!(refused.contains("already holds another result"));
}

#[test]
fn rkr1_a_refused_key_names_the_next_free_key() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    report(&daemon, "a", "1", "report-7-2", "again").unwrap();
    report(&daemon, "b", "1", "report-7-3", "other agent").unwrap();
    let refused = report(&daemon, "a", "1", "report-7", "corrected").unwrap_err();
    assert!(refused.contains(
        "report key report-7 already holds another result; send the changed report under a new key, such as report-7-3"
    ));
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 2);
}

#[test]
fn rkr1_the_changed_report_under_the_named_key_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    report(&daemon, "a", "1", "report-7-2", "corrected").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 2);
}

#[test]
fn rkr1_an_equal_retry_still_replays_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 1);
}
