use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::ClaudeCode;
use agents::claude_code::background::Process;
use agents::{AgentAdapter, Observation, cut_payload};
use contracts::{Kind, Status};
use serde_json::{Value, json};

use super::rq1::timeline;

const QUESTION: &str = "file it as drafted?";

fn is_answer(observation: &Observation) -> bool {
    matches!(observation, Observation::Signal(p)
        if p["hook_event_name"] == "PostToolUse" && p["tool_name"] == "AskUserQuestion")
}

fn is_opening(observation: &Observation) -> bool {
    matches!(observation, Observation::Signal(p)
        if p["hook_event_name"] == "PermissionRequest" && p["tool_name"] == "AskUserQuestion")
}

struct Marks {
    opening: bool,
    answer: bool,
    stop: bool,
}

fn replay() -> Vec<(Marks, Option<Status>)> {
    let now = Arc::new(AtomicI64::new(0));
    let clock = Arc::clone(&now);
    let mut adapter = ClaudeCode::new(move || clock.load(Ordering::SeqCst));
    let mut current = None;
    let mut seen = Vec::new();
    for (ms, observation) in timeline() {
        now.store(ms, Ordering::SeqCst);
        let marks = Marks {
            opening: is_opening(&observation),
            answer: is_answer(&observation),
            stop: matches!(&observation, Observation::Signal(p) if p["hook_event_name"] == "Stop"),
        };
        let observation = match observation {
            Observation::Signal(payload) => Observation::Signal(cut_payload(&payload)),
            other => other,
        };
        if let Some(status) = adapter.observe(observation).changed {
            current = Some(status);
        }
        seen.push((marks, current.clone()));
    }
    seen
}

#[test]
fn rq2_a_repl_question_stays_needs_you_until_answered() {
    let seen = replay();
    let opened = seen.iter().position(|(o, _)| o.opening).unwrap();
    let answered = seen.iter().position(|(o, _)| o.answer).unwrap();
    assert!(answered > opened + 10, "the Agent kept working meanwhile");
    let since = seen[opened].1.as_ref().unwrap().since;
    for (at, (_, status)) in seen[opened..answered].iter().enumerate() {
        let status = status.as_ref().unwrap();
        assert_eq!(status.kind, Kind::NeedsYou, "event {at} after the opening");
        assert_eq!(status.label, QUESTION);
        assert_eq!(status.since, since);
    }
}

#[test]
fn rq3_answering_a_repl_question_returns_to_working() {
    let seen = replay();
    let answered = seen.iter().position(|(o, _)| o.answer).unwrap();
    let after = seen[answered].1.as_ref().unwrap();
    assert_eq!(after.kind, Kind::Working);
    let before = seen[answered - 1].1.as_ref().unwrap();
    assert!(
        after.since > before.since,
        "needs-you's since is not reused"
    );
    let stopped = seen.iter().position(|(o, _)| o.stop).unwrap();
    let last = seen[stopped].1.as_ref().unwrap();
    assert_eq!(last.kind, Kind::Idle, "after the turn's Stop");
}

fn adapter() -> ClaudeCode {
    ClaudeCode::new(|| 1000)
}

fn hook(event: &str, tool: &str) -> Value {
    json!({"hook_event_name": event, "tool_name": tool, "tool_input": {"command": "true"}})
}

fn feed(adapter: &mut ClaudeCode, observation: Observation) -> Option<Status> {
    adapter.observe(observation).changed
}

fn signal(adapter: &mut ClaudeCode, payload: Value) -> Option<Status> {
    feed(adapter, Observation::Signal(payload))
}

#[test]
fn rq4_repl_question() {
    let mut a = adapter();
    signal(&mut a, hook("UserPromptSubmit", ""));
    let asked = signal(
        &mut a,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion",
            "tool_input": {"questions": [{"question": QUESTION}]}}),
    );
    assert_eq!(asked.map(|s| s.kind), Some(Kind::NeedsYou));
    let early = json!({"hook_event_name": "PostToolUse", "tool_name": "AskUserQuestion",
        "tool_use_id": "repl_call_2", "tool_response": {"questions": [], "answers": {}}});
    assert_eq!(signal(&mut a, early), None);
    assert_eq!(signal(&mut a, hook("PreToolUse", "Write")), None);
    assert_eq!(signal(&mut a, hook("PostToolUse", "Bash")), None);
    let answered = signal(
        &mut a,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "<event kind=\"repl-eval\">"}),
    );
    assert_eq!(answered.map(|s| s.kind), Some(Kind::Working));
}

#[test]
fn rq4_background_subagent_permission() {
    let mut a = adapter();
    signal(&mut a, hook("UserPromptSubmit", ""));
    signal(&mut a, hook("SubagentStart", ""));
    let asked = signal(
        &mut a,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "agent_id": "sub_1",
            "tool_input": {"command": "rm build"}}),
    );
    let asked = asked.unwrap();
    assert_eq!(asked.kind, Kind::NeedsYou);
    assert_eq!(signal(&mut a, hook("PreToolUse", "Read")), None);
    assert_eq!(signal(&mut a, hook("PostToolUse", "Read")), None);
    assert_eq!(
        signal(
            &mut a,
            json!({"hook_event_name": "PreToolUse", "tool_name": "Edit", "agent_id": "sub_1"})
        ),
        None
    );
    assert_eq!(feed(&mut a, Observation::Title("◐ work".into())), None);
    let answered = signal(
        &mut a,
        json!({"hook_event_name": "PostToolUse", "tool_name": "Bash", "agent_id": "sub_1"}),
    );
    assert_eq!(answered.map(|s| s.kind), Some(Kind::Working));
}

#[test]
fn rq4_dialog_during_background_shell() {
    let mut a = adapter();
    signal(&mut a, hook("UserPromptSubmit", ""));
    let busy = Process {
        pid: 9,
        parent: 1,
        started: 1,
        command: vec!["sleep".into(), "30".into()],
    };
    feed(
        &mut a,
        Observation::Processes {
            root: 1,
            table: Ok(vec![busy]),
        },
    );
    let asked = signal(&mut a, hook("PermissionRequest", "Bash")).unwrap();
    assert_eq!(asked.kind, Kind::NeedsYou);
    assert_eq!(signal(&mut a, hook("PostToolUse", "Read")), None);
    let busy_again = Process {
        pid: 9,
        parent: 1,
        started: 1,
        command: vec!["sleep".into(), "30".into()],
    };
    let held = feed(
        &mut a,
        Observation::Processes {
            root: 1,
            table: Ok(vec![busy_again]),
        },
    );
    assert_eq!(held, None);
    assert_eq!(
        feed(
            &mut a,
            Observation::Processes {
                root: 1,
                table: Ok(vec![])
            }
        ),
        None
    );
    let answered = signal(&mut a, hook("PostToolUse", "Bash"));
    assert_eq!(answered.map(|s| s.kind), Some(Kind::Working));
}
