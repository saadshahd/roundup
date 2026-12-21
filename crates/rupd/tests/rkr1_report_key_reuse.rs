#![allow(clippy::unwrap_used)]
use std::os::unix::fs::PermissionsExt;

fn daemon(dir: &std::path::Path) -> rupd::Daemon {
    let fake = dir.join("fake-claude");
    std::fs::write(&fake, "#!/bin/sh\nexit 0\n").unwrap();
    std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
    let rup = dir.join("rup");
    std::fs::write(&rup, "").unwrap();
    let launcher = agents::claude_code::Launcher::new(
        fake.to_str().unwrap(),
        dir.join("claude.json"),
        rup,
        None,
    );
    rupd::test_support::daemon_with_clock(dir, &dir.join("data"), launcher, || 1).0
}

#[test]
fn rkr1_a_refused_key_names_the_next_free_key() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "k", "done").unwrap();
    report(&daemon, "a", "1", "k-2", "more").unwrap();
    report(&daemon, "b", "1", "k-3", "done").unwrap();
    let refused = report(&daemon, "a", "1", "k", "other").unwrap_err();
    assert!(refused.contains(
        "report key k already holds another result; send the changed report under a new key, such as k-3"
    ));
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 2);
}

#[test]
fn rkr1_the_changed_report_under_the_named_key_is_accepted() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "k", "done").unwrap();
    report(&daemon, "a", "1", "k", "other").unwrap_err();
    report(&daemon, "a", "1", "k-2", "other").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 2);
}

#[test]
fn rkr1_an_equal_retry_still_replays_the_first() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "k", "done").unwrap();
    report(&daemon, "a", "1", "k", "done").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 1);
}
