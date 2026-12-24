#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use agents::claude_code::ClaudeCode;
use agents::{AgentAdapter, Observation};
use contracts::Kind;
use serde_json::{Value, json};

struct Run {
    adapter: ClaudeCode,
    now: Arc<AtomicI64>,
    kind: Kind,
}

impl Run {
    fn waiting(opening: Value) -> Self {
        let now = Arc::new(AtomicI64::new(1000));
        let clock = Arc::clone(&now);
        let mut adapter = ClaudeCode::new(move || clock.load(Ordering::SeqCst));
        adapter.observe(Observation::Signal(
            json!({"hook_event_name": "UserPromptSubmit", "prompt": "go", "prompt_id": "p1"}),
        ));
        let status = adapter
            .observe(Observation::Signal(opening))
            .changed
            .unwrap();
        assert_eq!(status.kind, Kind::NeedsYou);
        Self {
            adapter,
            now,
            kind: status.kind,
        }
    }

    fn title(&mut self, title: &str) {
        self.now.fetch_add(1000, Ordering::SeqCst);
        let folded = self.adapter.observe(Observation::Title(title.to_owned()));
        if let Some(status) = folded.changed {
            self.kind = status.kind;
        }
    }
}

fn main_thread() -> Value {
    json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash"})
}

fn helper() -> Value {
    json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash", "agent_id": "h1"})
}

#[test]
fn qc6_the_spinner_before_the_star_changes_nothing() {
    let mut run = Run::waiting(main_thread());
    run.title("◐ roundup");
    assert_eq!(run.kind, Kind::NeedsYou);
}

#[test]
fn qc6_the_spinner_after_the_star_ends_a_main_thread_wait() {
    let mut run = Run::waiting(main_thread());
    run.title("✳ roundup");
    assert_eq!(run.kind, Kind::NeedsYou);
    run.title("◐ roundup");
    assert_eq!(run.kind, Kind::Working);
}

#[test]
fn qc6_the_spinner_leaves_a_stop_that_has_no_wait() {
    let now = Arc::new(AtomicI64::new(1000));
    let clock = Arc::clone(&now);
    let mut adapter = ClaudeCode::new(move || clock.load(Ordering::SeqCst));
    adapter.observe(Observation::Signal(
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "go", "prompt_id": "p1"}),
    ));
    adapter.observe(Observation::Signal(
        json!({"hook_event_name": "Stop", "prompt_id": "p1",
               "last_assistant_message": "Let me know if anything else breaks."}),
    ));
    let asked = adapter
        .observe(Observation::Judged {
            turn: "1".into(),
            started: 1000,
            question: "Which branch?".into(),
        })
        .changed
        .unwrap();
    assert_eq!(asked.kind, Kind::NeedsYou);
    let mut run = Run {
        adapter,
        now,
        kind: asked.kind,
    };
    run.title("✳ roundup");
    run.title("◐ roundup");
    assert_eq!(run.kind, Kind::NeedsYou);
}

#[test]
fn qc6_a_helpers_interrupt_ends_only_an_open_wait_of_that_helper() {
    let interrupt = json!({"hook_event_name": "Interrupt", "agent_id": "h1"});
    let mut run = Run::waiting(helper());
    let ended = run
        .adapter
        .observe(Observation::Signal(interrupt.clone()))
        .changed
        .unwrap();
    assert_eq!(ended.kind, Kind::Working);
    run.adapter.observe(Observation::Signal(
        json!({"hook_event_name": "Stop", "prompt_id": "p1"}),
    ));
    let after = run.adapter.observe(Observation::Signal(interrupt)).changed;
    assert!(after.is_none(), "{after:?}");
}

#[test]
fn qc6_the_spinner_after_the_star_leaves_a_helpers_wait() {
    let mut run = Run::waiting(helper());
    run.title("✳ roundup");
    run.title("◐ roundup");
    assert_eq!(run.kind, Kind::NeedsYou);
}
