#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::ClaudeCode;
use agents::{AgentAdapter, Observation};
use contracts::{Kind, Status};
use serde_json::Value;

const RUN1: &str = include_str!("../../../spikes/hooks-state/log.run1.jsonl");
const RUN2: &str = include_str!("../../../spikes/hooks-state/log.run2.jsonl");
const FAILURE: &str = include_str!("../../../spikes/hooks-state/log.jsonl");

fn adapter() -> (ClaudeCode, Arc<AtomicI64>) {
    let now = Arc::new(AtomicI64::new(1000));
    let clock = Arc::clone(&now);
    (ClaudeCode::new(move || clock.load(Ordering::SeqCst)), now)
}

fn payloads(log: &str) -> Vec<Value> {
    log.lines()
        .map(|line| serde_json::from_str::<Value>(line).unwrap()["payload"].clone())
        .collect()
}

fn event(log: &str, name: &str) -> Value {
    payloads(log)
        .into_iter()
        .find(|payload| payload["hook_event_name"] == name)
        .unwrap_or_else(|| panic!("no {name} in fixture"))
}

fn signal(adapter: &mut ClaudeCode, payload: Value) -> Option<Status> {
    adapter.observe(Observation::Signal(payload)).changed
}

fn kind(status: Option<Status>) -> Kind {
    status.expect("status changed").kind
}

#[test]
fn a1_user_prompt_submit_gives_working() {
    let (mut adapter, _) = adapter();
    let status = signal(&mut adapter, event(RUN1, "UserPromptSubmit"));
    assert_eq!(kind(status), Kind::Working);
}

#[test]
fn a1_stop_gives_idle() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "UserPromptSubmit"));
    let status = signal(&mut adapter, event(RUN1, "Stop"));
    assert_eq!(kind(status), Kind::Idle);
}

#[test]
fn a1_permission_request_gives_needs_you_quoting_the_tool() {
    let (mut adapter, _) = adapter();
    let status = signal(&mut adapter, event(RUN1, "PermissionRequest")).unwrap();
    assert_eq!(status.kind, Kind::NeedsYou);
    assert_eq!(status.label, "Bash: touch x.txt");
}

#[test]
fn a1_permission_request_quotes_the_question_it_asks() {
    let (mut adapter, _) = adapter();
    let ask = payloads(RUN2)
        .into_iter()
        .find(|p| {
            p["tool_name"] == "AskUserQuestion" && p["hook_event_name"] == "PermissionRequest"
        })
        .unwrap();
    let status = signal(&mut adapter, ask).unwrap();
    assert_eq!(status.kind, Kind::NeedsYou);
    assert_eq!(status.label, "Do you prefer A or B?");
}

fn failure_label(error: Option<&str>) -> String {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(FAILURE, "UserPromptSubmit"));
    let mut payload = event(FAILURE, "StopFailure");
    let fields = payload.as_object_mut().unwrap();
    fields.remove("error_details");
    fields.remove("last_assistant_message");
    match error {
        Some(code) => fields.insert("error".into(), code.into()),
        None => fields.remove("error"),
    };
    let status = signal(&mut adapter, payload).unwrap();
    assert_eq!(status.kind, Kind::Error);
    status.label
}

#[test]
fn u5151b_failure_codes_have_actionable_labels() {
    let cases = [
        ("rate_limit", "request limit", "wait"),
        ("overloaded", "overloaded", "wait"),
        ("authentication_failed", "could not sign in", "sign in"),
        ("oauth_org_not_allowed", "organization", "check"),
        ("account_on_hold", "on hold", "restriction"),
        ("billing_error", "billing", "provider account"),
        ("invalid_request", "rejected the request", "revise"),
        ("model_not_found", "Model is unavailable", "choose"),
        (
            "server_error",
            "servers failed",
            "send the Agent a message to retry",
        ),
        ("max_output_tokens", "response limit", "smaller steps"),
        ("cloud_credential_error", "credentials", "repair"),
        (
            "unknown",
            "without a classified cause",
            "inspect its Terminal",
        ),
    ];
    for (code, cause, next) in cases {
        let label = failure_label(Some(code));
        assert!(
            label.contains(cause) && label.contains(next),
            "{code}: {label}"
        );
        assert!(!label.contains("next turn"), "{code}: {label}");
        assert!(label.ends_with('.'), "{code}: {label}");
        assert!(!label.contains('_'), "{code} leaked raw: {label}");
    }
}

#[test]
fn u5151b_unrecognized_and_missing_errors_remain_actionable() {
    let label = failure_label(Some("future_failure_5151"));
    assert!(
        label.contains("future_failure_5151")
            && label.contains("Terminal")
            && label.contains("retry")
            && !label.contains("next turn")
    );
    for missing in [None, Some(""), Some("  ")] {
        let label = failure_label(missing);
        assert!(
            label.contains("without a reason") && label.contains("Terminal"),
            "{label}"
        );
        assert_ne!(label, "error");
        assert!(!label.contains("next turn"), "{label}");
    }
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(FAILURE, "UserPromptSubmit"));
    let mut payload = event(FAILURE, "StopFailure");
    payload["error"] = "server_error".into();
    payload["error_details"] = "<img src=x onerror=alert(1)>".into();
    let status = signal(&mut adapter, payload).unwrap();
    assert!(!status.label.contains('<') && status.label.contains("servers failed"));
}

#[test]
fn a1_post_tool_use_after_needs_you_gives_working() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "PermissionRequest"));
    let status = signal(&mut adapter, event(RUN1, "PostToolUse"));
    assert_eq!(kind(status), Kind::Working);
}

#[test]
fn a1_pre_tool_use_after_a_stop_gives_working() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "Stop"));
    let status = signal(&mut adapter, event(RUN1, "PreToolUse"));
    assert_eq!(kind(status), Kind::Working);
}

#[test]
fn a1_a_failed_tool_is_not_an_agent_error() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN2, "PermissionRequest"));
    let status = signal(&mut adapter, event(RUN2, "PostToolUseFailure"));
    assert_eq!(kind(status), Kind::Working);
}

#[test]
fn a1_session_end_gives_done() {
    let (mut adapter, _) = adapter();
    let status = signal(&mut adapter, event(RUN1, "SessionEnd"));
    assert_eq!(kind(status), Kind::Done);
}

#[test]
fn a1_replaying_a_whole_run_yields_the_kinds_the_spike_saw() {
    let (mut adapter, _) = adapter();
    let kinds: Vec<Kind> = payloads(RUN1)
        .into_iter()
        .filter_map(|payload| signal(&mut adapter, payload))
        .map(|status| status.kind)
        .collect();
    assert_eq!(
        kinds,
        [
            Kind::Idle,
            Kind::Working,
            Kind::Idle,
            Kind::Working,
            Kind::NeedsYou,
            Kind::Working,
            Kind::Idle,
            Kind::Done,
        ]
    );
}

#[test]
fn a1_a_signal_that_repeats_the_status_changes_nothing() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "UserPromptSubmit"));
    assert_eq!(signal(&mut adapter, event(RUN1, "PreToolUse")), None);
}

#[test]
fn a1_an_unrecognised_payload_changes_nothing() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "UserPromptSubmit"));
    let unknown = serde_json::json!({"hook_event_name": "FutureEvent"});
    assert_eq!(signal(&mut adapter, unknown), None);
    assert_eq!(
        signal(&mut adapter, serde_json::json!("not an object")),
        None
    );
}

#[test]
fn a1_since_is_the_injected_clock_at_the_change_and_survives_a_relabel() {
    let (mut adapter, now) = adapter();
    now.store(5000, Ordering::SeqCst);
    let working = signal(&mut adapter, event(RUN1, "UserPromptSubmit")).unwrap();
    assert_eq!(working.since, 5000);

    now.store(6000, Ordering::SeqCst);
    let asking = signal(&mut adapter, event(RUN1, "PermissionRequest")).unwrap();
    assert_eq!(asking.since, 6000);

    now.store(7000, Ordering::SeqCst);
    let mut other = event(RUN1, "PermissionRequest");
    other["tool_name"] = "Write".into();
    let relabelled = signal(&mut adapter, other).unwrap();
    assert_eq!((relabelled.kind, relabelled.since), (Kind::NeedsYou, 6000));
}

#[test]
fn a3_exit_zero_is_done() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "UserPromptSubmit"));
    let status = adapter
        .observe(Observation::Exit { code: Some(0) })
        .changed
        .unwrap();
    assert_eq!(status.kind, Kind::Done);
}

#[test]
fn a3_non_zero_exit_is_an_error_naming_the_code() {
    let (mut adapter, _) = adapter();
    let status = adapter
        .observe(Observation::Exit { code: Some(3) })
        .changed
        .unwrap();
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Error, "exited 3")
    );
}

#[test]
fn a3_death_by_signal_is_an_error() {
    let (mut adapter, _) = adapter();
    let status = adapter
        .observe(Observation::Exit { code: None })
        .changed
        .unwrap();
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Error, "exited by signal")
    );
}

#[test]
fn a3_a_signal_after_exit_is_ignored() {
    let (mut adapter, _) = adapter();
    adapter.observe(Observation::Exit { code: Some(1) });
    assert_eq!(signal(&mut adapter, event(RUN1, "UserPromptSubmit")), None);
}

#[test]
fn a3_exit_after_a_clean_session_end_stays_done() {
    let (mut adapter, _) = adapter();
    signal(&mut adapter, event(RUN1, "SessionEnd"));
    assert_eq!(
        adapter.observe(Observation::Exit { code: Some(0) }).changed,
        None
    );
}

#[test]
fn a7_a_stopped_agent_stays_done_when_its_program_dies_by_signal() {
    let (mut adapter, _) = adapter();
    let status = adapter.observe(Observation::Stopped).changed.unwrap();
    assert_eq!(
        (status.kind, status.label.as_str()),
        (Kind::Done, "stopped")
    );
    assert_eq!(
        adapter.observe(Observation::Exit { code: None }).changed,
        None
    );
}

#[test]
fn u5151d_session_end_reasons_read_as_user_actions() {
    let end = |reason: Option<&str>| {
        let (mut adapter, _) = adapter();
        let mut payload = event(RUN1, "SessionEnd");
        match reason {
            Some(reason) => payload["reason"] = reason.into(),
            None => {
                payload.as_object_mut().expect("object").remove("reason");
            }
        }
        signal(&mut adapter, payload).expect("status").label
    };
    assert_eq!(end(None), "done");
    assert_eq!(end(Some("other")), "done");
    assert!(end(Some("logout")).contains("sign in"));
    assert!(end(Some("clear")).contains("send a message"));
    assert_eq!(
        end(Some("future_end_5151")),
        "Session ended: future_end_5151"
    );
    for raw in ["prompt_input_exit", "bypass_permissions_disabled"] {
        assert!(!end(Some(raw)).contains(raw), "{raw} must not show raw");
    }
}

#[test]
fn u5151d_status_labels_read_as_user_actions() {
    type Produce = Box<dyn Fn(&mut ClaudeCode) -> Option<Status>>;
    let cases: Vec<(&str, Produce, Kind, &str)> = vec![
        (
            "stopped",
            Box::new(|a| a.observe(Observation::Stopped).changed),
            Kind::Done,
            "stopped",
        ),
        (
            "exit by code",
            Box::new(|a| a.observe(Observation::Exit { code: Some(3) }).changed),
            Kind::Error,
            "exited 3",
        ),
        (
            "exit by signal",
            Box::new(|a| a.observe(Observation::Exit { code: None }).changed),
            Kind::Error,
            "signal",
        ),
        (
            "prompt refused",
            Box::new(|a| a.refuse_prompt()),
            Kind::Error,
            "prompt not accepted",
        ),
        (
            "conversation not saved",
            Box::new(|a| {
                a.observe(Observation::Failed(
                    "cannot save conversation: disk full".into(),
                ))
                .changed
            }),
            Kind::Error,
            "disk full",
        ),
        (
            "failed turn",
            Box::new(|a| {
                signal(a, event(FAILURE, "UserPromptSubmit"));
                signal(a, event(FAILURE, "StopFailure"))
            }),
            Kind::Error,
            "retry",
        ),
        (
            "ended session",
            Box::new(|a| signal(a, event(RUN1, "SessionEnd"))),
            Kind::Done,
            "send a message",
        ),
    ];
    for (name, produce, expected, mention) in cases {
        let (mut adapter, _) = adapter();
        let status = produce(&mut adapter).unwrap_or_else(|| panic!("{name}: no status"));
        assert_eq!(status.kind, expected, "{name}");
        assert!(status.label.contains(mention), "{name}: {}", status.label);
        assert!(!status.label.trim().is_empty(), "{name}");
        for raw in ["server_error", "StopFailure", "SessionEnd", "undefined"] {
            assert!(!status.label.contains(raw), "{name} leaks {raw}");
        }
    }
}
