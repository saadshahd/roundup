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
    assert!(refused.contains("report key already names another result"));
}
