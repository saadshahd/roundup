use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::background::Process;
use agents::claude_code::{ClaudeCode, SPINNER_HOLD, STAR_HOLD};
use agents::{AgentAdapter, Observation};
use contracts::Kind;
use serde_json::{Value, json};

fn adapter() -> (ClaudeCode, Arc<AtomicI64>) {
    let now = Arc::new(AtomicI64::new(1000));
    let clock = Arc::clone(&now);
    (ClaudeCode::new(move || clock.load(Ordering::SeqCst)), now)
}

fn hook(event: &str, tool: &str) -> Value {
    json!({"hook_event_name": event, "tool_name": tool, "tool_input": {"command": "true"}})
}

fn waits() -> Vec<(&'static str, Value, Value)> {
    vec![
        (
            "AskUserQuestion",
            json!({"hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion",
                "tool_input": {"questions": [{"question": "A or B?"}]}}),
            hook("PostToolUse", "AskUserQuestion"),
        ),
        (
            "permission prompt",
            hook("PermissionRequest", "Bash"),
            hook("PostToolUseFailure", "Bash"),
        ),
        (
            "plan approval",
            hook("PermissionRequest", "ExitPlanMode"),
            hook("PostToolUse", "ExitPlanMode"),
        ),
        (
            "MCP elicitation",
            json!({"hook_event_name": "Elicitation", "mcp_server_name": "files", "message": "Which folder?"}),
            hook("PostToolUse", "mcp__files__pick"),
        ),
    ]
}

fn others() -> Vec<(&'static str, Observation, Option<i64>)> {
    let signal = |payload: Value| Observation::Signal(payload);
    let busy = Process {
        pid: 9,
        parent: 1,
        started: 1,
        command: vec!["sleep".into(), "30".into()],
    };
    vec![
        ("PreToolUse", signal(hook("PreToolUse", "Read")), None),
        ("PostToolUse", signal(hook("PostToolUse", "Read")), None),
        (
            "PostToolUseFailure",
            signal(hook("PostToolUseFailure", "Read")),
            None,
        ),
        ("SubagentStart", signal(hook("SubagentStart", "")), None),
        ("SubagentStop", signal(hook("SubagentStop", "")), None),
        ("Notification", signal(hook("Notification", "")), None),
        ("PreCompact", signal(hook("PreCompact", "")), None),
        ("PostCompact", signal(hook("PostCompact", "")), None),
        ("MessageDisplay", signal(hook("MessageDisplay", "")), None),
        ("spinner", Observation::Title("◐ work".into()), None),
        ("star", Observation::Title("✳ idle".into()), None),
        ("star tick", Observation::Tick, Some(STAR_HOLD + 1)),
        ("spinner tick", Observation::Tick, Some(SPINNER_HOLD + 1)),
        ("delivery", Observation::Delivered, None),
        (
            "background work",
            Observation::Processes {
                root: 1,
                table: Ok(vec![busy]),
            },
            None,
        ),
        (
            "no background work",
            Observation::Processes {
                root: 1,
                table: Ok(vec![]),
            },
            None,
        ),
        (
            "stop check answer",
            Observation::Judged {
                turn: "0".into(),
                started: 0,
                question: "Which?".into(),
            },
            None,
        ),
        (
            "program report",
            Observation::Program {
                status: contracts::Status {
                    kind: Kind::Idle,
                    label: "idle".into(),
                    since: 1,
                    finished: "0".into(),
                    waiting: None,
                },
                blocked: None,
            },
            None,
        ),
    ]
}

fn open(opening: &Value) -> (ClaudeCode, Arc<AtomicI64>, contracts::Status) {
    let (mut adapter, now) = adapter();
    adapter.observe(Observation::Signal(hook("UserPromptSubmit", "")));
    let asking = adapter
        .observe(Observation::Signal(opening.clone()))
        .changed
        .unwrap();
    assert_eq!(asking.kind, Kind::NeedsYou);
    (adapter, now, asking)
}

#[test]
fn u8030a_no_other_event_ends_an_open_wait() {
    for (wait, opening, _) in waits() {
        for (event, observation, advance) in others() {
            let (mut adapter, now, _) = open(&opening);
            if let Some(ms) = advance {
                now.fetch_add(ms, Ordering::SeqCst);
            }
            let folded = adapter.observe(observation);
            assert_eq!(folded.changed, None, "{event} changed a {wait}");
        }
    }
}

#[test]
fn u8030a_the_answer_the_interrupt_and_the_stop_end_it() {
    for (wait, opening, answer) in waits() {
        let (mut adapter, _, _) = open(&opening);
        let status = adapter.observe(Observation::Signal(answer)).changed;
        assert_eq!(status.map(|s| s.kind), Some(Kind::Working), "{wait} answer");

        let (mut adapter, _, _) = open(&opening);
        adapter.observe(Observation::Interrupted);
        let status = adapter
            .observe(Observation::Signal(hook("PreToolUse", "Read")))
            .changed;
        assert_eq!(status.map(|s| s.kind), Some(Kind::Working), "{wait} Esc");

        for (event, kind) in [
            ("Stop", Kind::Idle),
            ("StopFailure", Kind::Error),
            ("SessionStart", Kind::Idle),
            ("SessionEnd", Kind::Done),
        ] {
            let (mut adapter, _, _) = open(&opening);
            let status = adapter
                .observe(Observation::Signal(hook(event, "")))
                .changed;
            assert_eq!(status.map(|s| s.kind), Some(kind), "{wait} {event}");
        }

        let (mut adapter, _, _) = open(&opening);
        let status = adapter.observe(Observation::Exit { code: Some(0) }).changed;
        assert_eq!(status.map(|s| s.kind), Some(Kind::Done), "{wait} exit");
    }
}

#[test]
fn u8030d_a_subagents_prompt_outlives_the_main_threads_same_tool() {
    let sub = |event: &str, id: &str| {
        let mut payload = hook(event, "Bash");
        payload["agent_id"] = json!(id);
        payload
    };
    let (mut adapter, _, _) = open(&sub("PermissionRequest", "sub"));
    for ended_by in [
        hook("PostToolUse", "Bash"),
        sub("PostToolUseFailure", "other"),
    ] {
        assert_eq!(adapter.observe(Observation::Signal(ended_by)).changed, None);
    }
    let status = adapter
        .observe(Observation::Signal(sub("PostToolUse", "sub")))
        .changed;
    assert_eq!(status.map(|s| s.kind), Some(Kind::Working));
}
