//! AY12: fail-safe OSC 7501 `state=blocked` handling for agy prompts (MCP, outside-workspace file
//! creation, omitted/unknown kind, empty msg fallback, mid-session and persisting startup auth,
//! and empty `AGY_CLI_OSC7501`).

use super::launch::launch_with;
use super::tests::{Setup, fold, kind, osc_observation, recorded, replay, signal};
use super::{starting, starting_prompted};
use crate::Observation;
use contracts::{Kind, Status};
use std::ffi::OsString;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

#[test]
fn ay12_launch_treats_empty_osc7501_as_unset() {
    let setup = Setup::new();
    let base = setup.var();
    let empty = |name: &str| match name {
        "AGY_CLI_OSC7501" => Some(OsString::new()),
        other => base(other),
    };
    let (_, env) = launch_with(empty, &setup.request()).unwrap();
    assert_eq!(env.get("AGY_CLI_OSC7501").map(String::as_str), Some("on"));
}

#[test]
fn ay12_mcp_and_file_create_permission_recordings_mark_needs_you_and_clear() {
    let (mcp, finished) = replay(include_str!("recorded/mcp_permission.json"));
    assert_eq!(
        mcp,
        vec![
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
            (Kind::Working, "working".into()),
            (
                Kind::NeedsYou,
                "Approve McpTool: probemcp_probemcp/probe_ping".into()
            ),
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 2);

    let (file_create, finished) = replay(include_str!("recorded/file_create_permission.json"));
    assert_eq!(
        file_create,
        vec![
            (Kind::Working, "working".into()),
            (
                Kind::NeedsYou,
                "Approve Edit: Write: /private/var/tmp/probe-agy-out-ovccgm2c/created.txt".into()
            ),
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 1);
}

#[test]
fn ay12_blocked_with_unknown_or_omitted_kind_marks_needs_you() {
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    let blocked = Observation::Program {
        status: Status {
            kind: Kind::NeedsYou,
            label: "Confirm external action".into(),
            since: 1,
            finished: "0".into(),
            waiting: None,
        },
        blocked: None,
    };
    assert_eq!(
        adapter.observe(blocked).changed.map(|s| (s.kind, s.label)),
        Some((Kind::NeedsYou, "Confirm external action".into()))
    );
    assert_eq!(
        kind(&adapter.observe(osc_observation("7501;state=working:app=antigravity"))),
        Some(Kind::Working)
    );
}

#[test]
fn ay12_blocked_with_empty_msg_uses_readable_fallback_label() {
    for (blocked, expected) in [
        (Some(terminal::BlockedKind::Permission), "needs permission"),
        (Some(terminal::BlockedKind::Question), "asks a question"),
        (Some(terminal::BlockedKind::Auth), "needs sign-in"),
        (None, "needs input"),
    ] {
        for empty in ["", "   "] {
            let mut adapter = fold();
            signal(&mut adapter, recorded("PreInvocation"));
            let folded = adapter.observe(Observation::Program {
                status: Status {
                    kind: Kind::NeedsYou,
                    label: empty.into(),
                    since: 1,
                    finished: "0".into(),
                    waiting: None,
                },
                blocked,
            });
            assert_eq!(
                folded.changed.map(|s| (s.kind, s.label)),
                Some((Kind::NeedsYou, expected.into())),
                "blocked={blocked:?} empty={empty:?}"
            );
        }
    }
}

#[test]
fn ay12_mid_session_auth_marks_needs_you_and_persisting_startup_auth_escalates_after_one_second() {
    let clock = Arc::new(AtomicI64::new(100));
    let mut startup = starting({
        let clock = Arc::clone(&clock);
        move || clock.load(Ordering::SeqCst)
    })
    .0;
    let auth = || {
        osc_observation("7501;state=blocked:kind=auth:app=antigravity:msg=U2lnbiBpbiByZXF1aXJlZA==")
    };
    let first = startup.observe(auth());
    assert!(first.changed.is_none());
    assert_eq!(first.view.next_due, Some(1_100));

    // A repeated auth report before the deadline keeps the original 1 s deadline.
    clock.store(500, Ordering::SeqCst);
    let repeat = startup.observe(auth());
    assert!(repeat.changed.is_none());
    assert_eq!(repeat.view.next_due, Some(1_100));

    clock.store(1_099, Ordering::SeqCst);
    assert!(startup.observe(Observation::Tick).changed.is_none());

    clock.store(1_100, Ordering::SeqCst);
    let escalated = startup.observe(Observation::Tick);
    assert_eq!(
        escalated.changed.map(|s| (s.kind, s.label)),
        Some((Kind::NeedsYou, "Sign in required".into()))
    );
    assert_eq!(escalated.view.next_due, None);

    // Clearing the startup flash within 1 s cancels the pending escalation.
    clock.store(100, Ordering::SeqCst);
    let mut flash = starting({
        let clock = Arc::clone(&clock);
        move || clock.load(Ordering::SeqCst)
    })
    .0;
    assert_eq!(flash.observe(auth()).view.next_due, Some(1_100));
    clock.store(140, Ordering::SeqCst);
    let cleared = flash.observe(osc_observation("7501;state=idle:app=antigravity"));
    assert!(cleared.changed.is_none());
    assert_eq!(cleared.view.next_due, None);
    clock.store(2_000, Ordering::SeqCst);
    assert!(flash.observe(Observation::Tick).changed.is_none());

    // Mid-session (after the first Working turn), kind=auth opens needs-you immediately.
    let mut mid = fold();
    signal(&mut mid, recorded("PreInvocation"));
    let immediate = mid.observe(auth());
    assert_eq!(
        immediate.changed.map(|s| (s.kind, s.label)),
        Some((Kind::NeedsYou, "Sign in required".into()))
    );
    assert_eq!(immediate.view.next_due, None);

    // AY10 prompted spawn starts Working, yet still suppresses a startup auth flash until its
    // first real turn signal arrives.
    clock.store(100, Ordering::SeqCst);
    let mut prompted = starting_prompted({
        let clock = Arc::clone(&clock);
        move || clock.load(Ordering::SeqCst)
    })
    .0;
    assert_eq!(prompted.observe(auth()).view.next_due, Some(1_100));
    clock.store(140, Ordering::SeqCst);
    assert!(
        prompted
            .observe(osc_observation("7501;state=idle:app=antigravity"))
            .changed
            .is_none()
    );
    signal(&mut prompted, recorded("PreInvocation"));
    let mid_prompted = prompted.observe(auth());
    assert_eq!(
        mid_prompted.changed.map(|s| (s.kind, s.label)),
        Some((Kind::NeedsYou, "Sign in required".into()))
    );
}

#[test]
fn ww7_an_agy_permission_report_records_a_quick_ask_with_y_and_n() {
    let mut adapter = fold();
    let folded = adapter.observe(osc_observation(
        "7501;state=blocked:kind=permission:msg=QXBwcm92ZSBSdW46IGdpdCBwdXNo",
    ));
    let record = folded.changed.unwrap().waiting.unwrap();
    assert_eq!(record.weight, contracts::Weight::Quick);
    assert_eq!(record.ask.as_deref(), Some("Approve Run: git push"));
    assert_eq!(record.keys, Some(vec!["y".to_owned(), "n".to_owned()]));
    let mut adapter = fold();
    let folded = adapter.observe(osc_observation("7501;state=blocked:kind=permission"));
    assert!(folded.changed.unwrap().waiting.unwrap().ask.is_none());
}
