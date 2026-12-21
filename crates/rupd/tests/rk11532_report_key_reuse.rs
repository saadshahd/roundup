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
fn rk11532a_a_refused_key_names_its_report_and_a_new_key() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    let refused = report(&daemon, "a", "1", "report-7", "corrected").unwrap_err();
    assert!(refused.contains("report key already names another result"));
    assert!(refused.contains("report-7"));
    assert!(refused.contains("holds report 1"));
    assert!(refused.contains("new key"));
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 1);
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 1);
}

#[test]
fn rk11532b_a_later_report_under_a_new_key_is_recorded() {
    let dir = tempfile::tempdir().unwrap();
    let daemon = daemon(dir.path());
    let report = rupd::test_support::record_keyed_report;
    report(&daemon, "a", "1", "report-7", "done").unwrap();
    report(&daemon, "a", "1", "report-7-2", "corrected").unwrap();
    assert_eq!(rupd::test_support::reports_of(&daemon, "a"), 2);
}
