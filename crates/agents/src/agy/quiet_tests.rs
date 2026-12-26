use super::tests::{recorded, signal};
use crate::{AgentAdapter, Observation, STALL_MS};
use serde_json::json;
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

fn clocked() -> (Arc<AtomicI64>, Box<dyn AgentAdapter + Send>) {
    let now = Arc::new(AtomicI64::new(0));
    let clock = now.clone();
    let adapter = super::starting(move || clock.load(Ordering::SeqCst)).0;
    (now, adapter)
}

fn tool(event: &str) -> serde_json::Value {
    json!({ "hookEventName": event, "toolCall": { "name": "run_command" } })
}

#[test]
fn ay25_ten_awake_quiet_minutes_count_an_agy_agent_stalled() {
    let (now, mut adapter) = clocked();
    now.store(1_000, Ordering::SeqCst);
    signal(&mut adapter, recorded("PreInvocation"));
    let view = adapter.observe(Observation::Tick).view;
    assert_eq!(view.quiet_since, Some(1_000));
    signal(&mut adapter, recorded("Stop"));
    assert_eq!(adapter.observe(Observation::Tick).view.quiet_since, None);
}

#[test]
fn ay25_a_running_tool_call_is_activity() {
    let (now, mut adapter) = clocked();
    now.store(1_000, Ordering::SeqCst);
    signal(&mut adapter, recorded("PreInvocation"));
    signal(&mut adapter, tool("PreToolUse"));
    now.store(5 * STALL_MS, Ordering::SeqCst);
    assert_eq!(adapter.observe(Observation::Tick).view.quiet_since, None);
    let after = signal(&mut adapter, tool("PostToolUse")).view;
    assert_eq!(after.quiet_since, Some(5 * STALL_MS));
}
