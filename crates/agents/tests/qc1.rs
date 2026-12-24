#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use agents::claude_code::ClaudeCode;
use agents::{AgentAdapter, Observation};
use contracts::Status;
use serde_json::{Value, json};

fn signal(adapter: &mut ClaudeCode, payload: Value) -> Option<Status> {
    adapter.observe(Observation::Signal(payload)).changed
}

#[test]
fn qc1_every_engine_marks_a_stop_and_an_ask_apart() {
    let mut stop = ClaudeCode::new(|| 1000);
    signal(
        &mut stop,
        json!({"hook_event_name": "UserPromptSubmit", "prompt": "ship it", "prompt_id": "p1"}),
    );
    signal(
        &mut stop,
        json!({"hook_event_name": "Stop", "prompt_id": "p1",
               "last_assistant_message": "Let me know if anything else breaks."}),
    );
    let asked = stop
        .observe(Observation::Judged {
            turn: "1".into(),
            started: 1000,
            question: "Which branch?".into(),
        })
        .changed
        .unwrap();
    assert!(asked.waiting.unwrap().stop);

    let mut dialog = ClaudeCode::new(|| 1000);
    let permission = signal(
        &mut dialog,
        json!({"hook_event_name": "PermissionRequest", "tool_name": "Bash",
               "tool_input": {"command": "rm -rf build"}}),
    )
    .unwrap();
    assert!(!permission.waiting.unwrap().stop);
}
