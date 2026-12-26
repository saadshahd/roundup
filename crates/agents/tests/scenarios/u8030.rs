use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::background::Process;
use agents::claude_code::{ClaudeCode, SPINNER_HOLD, STAR_HOLD};
use agents::{AgentAdapter, Observation};
use contracts::{Kind, Status};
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

        for (event, kind) in [
            ("Interrupt", Kind::Idle),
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

fn from_helper(event: &str, tool: &str, id: &str) -> Value {
    let mut payload = hook(event, tool);
    payload["agent_id"] = json!(id);
    payload
}

fn kind_after(adapter: &mut ClaudeCode, observations: Vec<Observation>) -> Kind {
    let mut kind = None;
    for observation in observations {
        kind = adapter
            .observe(observation)
            .changed
            .map(|s| s.kind)
            .or(kind);
    }
    kind.unwrap()
}

#[test]
fn u8030e_the_spinner_after_the_dialogs_star_ends_the_wait_in_either_order() {
    let star = || Observation::Title("✳ work".into());
    let spinner = || Observation::Title("◑ work".into());
    let helper = (
        "a helper's prompt",
        from_helper("PermissionRequest", "Bash", "h1"),
    );
    let openings = waits()
        .into_iter()
        .map(|(wait, opening, _)| (wait, opening))
        .chain([helper]);
    for (wait, opening) in openings {
        for star_first in [true, false] {
            let (mut adapter, _) = adapter();
            let ask = Observation::Signal(opening.clone());
            let dialog = if star_first {
                vec![star(), ask]
            } else {
                vec![ask, star()]
            };
            let mut before = vec![
                Observation::Signal(hook("UserPromptSubmit", "")),
                spinner(),
                Observation::Signal(hook("PreToolUse", "Bash")),
            ];
            before.extend(dialog);
            let case = format!("{wait}, star first: {star_first}");
            assert_eq!(kind_after(&mut adapter, before), Kind::NeedsYou, "{case}");
            let answered = adapter.observe(spinner()).changed.expect(&case);
            assert_eq!(answered.kind, Kind::Working, "{case}");
            assert_eq!(answered.finished, "0", "{case}");
        }
    }
}

#[test]
fn u8030e_a_star_from_before_the_tool_call_proves_no_dialog() {
    let (mut adapter, _) = adapter();
    let kind = kind_after(
        &mut adapter,
        vec![
            Observation::Signal(hook("UserPromptSubmit", "")),
            Observation::Title("✳ work".into()),
            Observation::Signal(from_helper("PreToolUse", "Bash", "h1")),
            Observation::Signal(from_helper("PermissionRequest", "Bash", "h1")),
            Observation::Title("◐ work".into()),
        ],
    );
    assert_eq!(kind, Kind::NeedsYou);
}

#[test]
fn u8030f_one_answer_leaves_the_other_dialog_open() {
    let read = |event: &str, path: &str| {
        json!({"hook_event_name": event, "tool_name": "Read",
            "tool_input": {"file_path": path, "command": path}})
    };
    for (first, then) in [("a", "b"), ("b", "a")] {
        let (mut adapter, _, asking) = open(&read("PermissionRequest", "a"));
        adapter.observe(Observation::Signal(read("PermissionRequest", "b")));
        adapter.observe(Observation::Signal(read("PostToolUse", first)));
        let shown = adapter.observe(Observation::Declared(contracts::Weight::Deep));
        let shown = shown.changed.unwrap();
        assert_eq!(shown.kind, Kind::NeedsYou, "{first} answered");
        assert_eq!(shown.label, format!("Read: {then}"));
        assert_eq!(shown.since, asking.since);
        let last = adapter.observe(Observation::Signal(read("PostToolUse", then)));
        assert_eq!(last.changed.map(|s| s.kind), Some(Kind::Working));
    }
}

#[test]
fn u8030g_the_main_threads_turn_leaves_a_subagents_dialog_open() {
    let turn = |event: &str, id: &str| {
        Observation::Signal(
            json!({"hook_event_name": event, "prompt_id": id, "prompt": "go",
            "last_assistant_message": "Noted."}),
        )
    };
    let (mut adapter, now, _) = open(&from_helper("PermissionRequest", "Bash", "h1"));
    adapter.observe(Observation::Title("✳ work".into()));
    now.fetch_add(500, Ordering::SeqCst);
    for observation in [
        turn("UserPromptSubmit", "p2"),
        turn("Stop", "p2"),
        turn("UserPromptSubmit", "p3"),
        turn("StopFailure", "p3"),
        turn("UserPromptSubmit", "p4"),
    ] {
        let folded = adapter.observe(observation);
        assert_eq!(folded.changed, None);
    }
    let ended = kind_after(
        &mut adapter,
        vec![Observation::Title("◐ work".into()), turn("Stop", "p4")],
    );
    assert_eq!(ended, Kind::Idle, "the turn that ran on still ends");
}

#[test]
fn u8030g_a_subagent_that_ends_takes_its_dialog_with_it() {
    let (mut adapter, _, _) = open(&from_helper("PermissionRequest", "Bash", "h1"));
    let other = adapter.observe(Observation::Signal(from_helper("SubagentStop", "", "h2")));
    assert_eq!(other.changed, None);
    let own = adapter.observe(Observation::Signal(from_helper("SubagentStop", "", "h1")));
    assert_eq!(own.changed.map(|s| s.kind), Some(Kind::Working));
}

fn main_and_helper_ask() -> ClaudeCode {
    let (mut adapter, _, _) = open(&hook("PermissionRequest", "Bash"));
    adapter.observe(Observation::Signal(from_helper(
        "PermissionRequest",
        "Bash",
        "h1",
    )));
    adapter
}

#[test]
fn u8030h_roundups_escape_ends_no_wait_by_itself() {
    let mut adapter = main_and_helper_ask();
    for observation in [
        Observation::Interrupted,
        Observation::Signal(hook("Interrupt", "")),
        Observation::QuietPrompt,
        Observation::Signal(from_helper("PreToolUse", "Read", "h2")),
    ] {
        assert_eq!(adapter.observe(observation).changed, None);
    }
    let status = adapter.observe(Observation::Signal(from_helper(
        "PostToolUse",
        "Bash",
        "h1",
    )));
    assert_eq!(status.changed.map(|s| s.kind), Some(Kind::Working));
}

#[test]
fn u8030h_an_idle_report_ends_a_refused_dialog_without_the_interrupt_hook() {
    let report = |kind| Observation::Program {
        status: Status {
            kind,
            label: String::new(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        },
        blocked: None,
    };
    let (mut adapter, _, _) = open(&hook("PermissionRequest", "Bash"));
    assert_eq!(adapter.observe(report(Kind::Idle)).changed, None);
    adapter.observe(report(Kind::NeedsYou));
    let refused = adapter.observe(report(Kind::Idle)).changed.unwrap();
    assert_eq!((refused.kind, refused.finished.as_str()), (Kind::Idle, "0"));
}
