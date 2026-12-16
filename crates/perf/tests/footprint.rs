//! Scenario U8892e (`scenarios/terminal-emulator-release.md`): the verdict on a fixture `footprint` output.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use perf::footprint::{drive_guard, judge};

#[test]
fn u8892e_the_webview_observer_judges_a_footprint_against_400_mb() {
    let printed = |mb: u32| format!("Footprint: {mb} MB\n");

    assert_eq!(
        judge(&printed(401), 77, 10, 10),
        (1, "footprint 77: 401 MB".into())
    );
    assert_eq!(
        judge(&printed(399), 77, 10, 10),
        (0, "footprint 77: 399 MB".into())
    );
    assert_eq!(judge(&printed(399), 77, 9, 10).0, 2);
    assert_eq!(judge(&printed(399), 77, 10, 9).0, 2);
    assert_eq!(judge("no figure", 77, 10, 10).0, 2);
}

#[test]
fn u8892e_drive_mode_requires_macos_and_window_approval() {
    assert!(drive_guard(Some("1"), "macos").is_ok());
    assert!(drive_guard(None, "macos").is_err());
    assert!(drive_guard(Some("1"), "linux").is_err());
}
