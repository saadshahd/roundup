use std::path::Path;

use serde_json::Value;

use crate::hooks::text;
use crate::log_tail;
use crate::program_turn::{AgentTurn, Subagent};

const TAIL: u64 = 64 * 1024;
const ITEMS: u64 = 256 * 1024;

pub(super) fn ended_turn(agent: &Subagent) -> Option<String> {
    let tail = log_tail::read(&agent.log, TAIL).ok()?;
    let mut states = tail.lines().rev().filter_map(state).peekable();
    let (_, last) = states.peek().filter(|(over, _)| *over)?.clone();
    let over = match &agent.turn {
        AgentTurn::On(turn) => states.any(|(over, ended)| over && ended == *turn),
        AgentTurn::After(turn) => last != *turn,
        AgentTurn::Over(_) => true,
    };
    over.then_some(last)
}

pub(super) fn proposes_plan(log: &Path, turn: &str) -> bool {
    completed(log, "Plan", |event| text(event, "turn_id") == Some(turn)).is_some()
}

pub(super) fn agent_reached(log: &Path, call: &str) -> Option<String> {
    let item = completed(log, "SubAgentActivity", |event| {
        event.get("item").and_then(|item| text(item, "id")) == Some(call)
    })?;
    text(&item, "agent_thread_id").map(str::to_owned)
}

fn completed(log: &Path, kind: &str, wanted: impl Fn(&Value) -> bool) -> Option<Value> {
    let tail = log_tail::read(log, ITEMS).ok()?;
    let mut lines = tail.lines().rev().filter(|line| line.contains(kind));
    lines.find_map(|line| {
        let line: Value = serde_json::from_str(line).ok()?;
        let event = line.get("payload")?;
        let item = event.get("item")?;
        let named =
            text(event, "type") == Some("item_completed") && text(item, "type") == Some(kind);
        (named && wanted(event)).then(|| item.clone())
    })
}

fn state(line: &str) -> Option<(bool, String)> {
    let line: Value = serde_json::from_str(line).ok()?;
    if text(&line, "type") != Some("event_msg") {
        return None;
    }
    let event = line.get("payload")?;
    let over = match text(event, "type")? {
        "task_started" => false,
        "task_complete" | "turn_aborted" => true,
        _ => return None,
    };
    let turn = text(event, "turn_id").unwrap_or_default();
    Some((over, turn.to_owned()))
}
