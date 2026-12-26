#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use agents::claude_code::ClaudeCode;
use agents::{AgentAdapter, Observation};
use contracts::{Kind, Status, WaitingRecord, Weight};
use serde_json::{Value, json};

static LOGGED: std::sync::Mutex<Vec<String>> = std::sync::Mutex::new(Vec::new());

struct Capture;

impl log::Log for Capture {
    fn enabled(&self, _: &log::Metadata) -> bool {
        true
    }
    fn log(&self, record: &log::Record) {
        LOGGED.lock().unwrap().push(record.args().to_string());
    }
    fn flush(&self) {}
}

fn adapter() -> ClaudeCode {
    ClaudeCode::new(|| 1000)
}

fn signal(adapter: &mut ClaudeCode, payload: Value) -> Option<Status> {
    adapter.observe(Observation::Signal(payload)).changed
}

fn prompt(adapter: &mut ClaudeCode, text: &str) {
    signal(
        adapter,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": text, "prompt_id": "p1"}),
    );
}

fn permission(adapter: &mut ClaudeCode) -> Status {
    signal(
        adapter,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
               "tool_input": {"command": "rm -rf build\nand more"}}),
    )
    .unwrap()
}

fn judged_ask(adapter: &mut ClaudeCode) -> Status {
    signal(
        adapter,
        json!({"hook_event_name": "Stop", "prompt_id": "p1",
               "last_assistant_message": "Let me know if anything else breaks."}),
    );
    adapter
        .observe(Observation::Judged {
            turn: "1".into(),
            started: 1000,
            question: "Which branch?".into(),
        })
        .changed
        .unwrap()
}

fn record(status: &Status) -> &WaitingRecord {
    status.waiting.as_deref().expect("a record")
}

#[test]
fn ww1_a_permission_request_records_a_quick_ask_with_y_and_n() {
    let mut agent = adapter();
    let status = permission(&mut agent);
    assert_eq!(status.kind, Kind::NeedsYou);
    let waiting = record(&status);
    assert_eq!(waiting.ask.as_deref(), Some("Bash: rm -rf build and more"));
    assert_eq!(waiting.keys, Some(vec!["y".to_owned(), "n".to_owned()]));
    assert_eq!(waiting.weight, Weight::Quick);
}

#[test]
fn ww2_a_stop_that_asks_records_the_judge_label_and_reads_deep() {
    let mut agent = adapter();
    prompt(&mut agent, "ship it");
    let status = judged_ask(&mut agent);
    let waiting = record(&status);
    assert_eq!(waiting.ask.as_deref(), Some("Which branch?"));
    assert_eq!(waiting.keys, None);
    assert_eq!(waiting.weight, Weight::Deep);
}

#[test]
fn ww3_was_doing_is_the_order_title_else_the_last_prompt_on_one_line() {
    let long = format!("first line {}\nsecond", "x".repeat(100));
    let mut agent = adapter();
    prompt(&mut agent, &long);
    let doing = record(&permission(&mut agent)).was_doing.clone().unwrap();
    assert_eq!(doing.chars().count(), 80);
    assert!(doing.starts_with("first line x"));

    agent.observe(Observation::Order(Some("Fix the rail".into())));
    prompt(&mut agent, "again");
    let status = permission(&mut agent);
    assert_eq!(record(&status).was_doing.as_deref(), Some("Fix the rail"));

    let mut bare = adapter();
    assert_eq!(record(&permission(&mut bare)).was_doing, None);
}

#[test]
fn ww4_an_undeclared_ask_reads_deep_and_a_permission_request_reads_quick() {
    let mut agent = adapter();
    prompt(&mut agent, "go");
    assert_eq!(record(&judged_ask(&mut agent)).weight, Weight::Deep);

    let mut agent = adapter();
    permission(&mut agent);
    let declared = agent
        .observe(Observation::Declared(Weight::Deep))
        .changed
        .unwrap();
    assert_eq!(record(&declared).weight, Weight::Deep);
    assert_eq!(record(&declared).keys.as_ref().map(Vec::len), Some(2));

    signal(
        &mut agent,
        json!({"hook_event_name": "PostToolUse", "tool_name": "Bash"}),
    );
    assert_eq!(record(&permission(&mut agent)).weight, Weight::Quick);
}

#[test]
fn ww5_a_missing_field_is_absent_not_empty() {
    let mut agent = adapter();
    let status = signal(
        &mut agent,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
               "tool_input": {"questions": [{"question": "Which one?"}]}}),
    )
    .unwrap();
    let waiting = record(&status);
    assert_eq!(waiting.ask.as_deref(), Some("Which one?"));
    assert_eq!(waiting.keys, None);
    assert_eq!(waiting.was_doing, None);
    let wire = serde_json::to_value(waiting).unwrap();
    assert_eq!(wire, json!({"weight": "quick", "ask": "Which one?"}));
}

#[test]
fn ww5_an_ask_sent_as_a_message_records_nothing() {
    let mut agent = adapter();
    prompt(&mut agent, "ask the lead");
    let idle = signal(
        &mut agent,
        json!({"hook_event_name": "Stop", "prompt_id": "p1",
               "last_assistant_message": "Sent the question to the lead."}),
    )
    .unwrap();
    assert_eq!(idle.kind, Kind::Idle);
    assert_eq!(idle.waiting, None);
}

#[test]
fn ww6_the_record_follows_its_status_revision() {
    let mut agent = adapter();
    prompt(&mut agent, "go");
    let first = permission(&mut agent);
    assert!(first.waiting.is_some());
    let second = signal(
        &mut agent,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Edit",
               "tool_input": {"command": "x"}}),
    )
    .unwrap();
    assert_eq!(record(&second).ask.as_deref(), Some("Edit: x"));
    signal(
        &mut agent,
        json!({"hook_event_name": "PostToolUse", "tool_name": "Bash"}),
    );
    let working = signal(
        &mut agent,
        json!({"hook_event_name": "PostToolUse", "tool_name": "Edit"}),
    )
    .unwrap();
    assert_eq!(working.kind, Kind::Working);
    assert_eq!(working.waiting, None);
}

#[test]
fn ww6_a_bad_hook_payload_passes_on_and_logs_once() {
    if log::set_logger(&Capture).is_ok() {
        log::set_max_level(log::LevelFilter::Warn);
    }
    let mut agent = adapter();
    let bad = json!({"hook_event_name": "PermissionRequest", "tool_input": 7});
    let first = signal(&mut agent, bad.clone()).unwrap();
    assert_eq!(first.kind, Kind::NeedsYou);
    assert_eq!(first.waiting, None);
    assert_eq!(signal(&mut agent, bad), None);
    let mut other = adapter();
    signal(
        &mut other,
        json!({"hook_event_name": "PermissionRequest", "tool_input": 7}),
    );
    let lines = LOGGED.lock().unwrap();
    let ours = lines.iter().filter(|l| l.contains("names no tool")).count();
    assert_eq!(ours, 2, "{lines:?}: once per adapter, not per event");
}
