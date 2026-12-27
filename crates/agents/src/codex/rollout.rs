use std::collections::BTreeSet;
use std::io::ErrorKind;
use std::path::Path;

use serde_json::Value;

use crate::hooks::text;
use crate::log_tail;
use crate::program_turn::{AgentTurn, LoggedCommand, Subagent};

const TAIL: u64 = 64 * 1024;
const ITEMS: u64 = 256 * 1024;
const SESSIONS: u64 = 64 * 1024 * 1024;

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

pub(super) fn running_commands(log: &Path) -> Option<Vec<LoggedCommand>> {
    let (lines, read_to) = log_tail::read_lines(log, SESSIONS).ok()?;
    let running = still_running(BTreeSet::new(), &lines).into_iter();
    let logged = |id| LoggedCommand {
        id,
        log: log.to_owned(),
        read_to,
    };
    Some(running.map(logged).collect())
}

pub(super) fn command_ended(command: &LoggedCommand) -> bool {
    match log_tail::read_from(&command.log, command.read_to) {
        Ok(Some(lines)) => still_running([command.id.clone()].into(), &lines).is_empty(),
        Ok(None) => true,
        Err(err) => err.kind() == ErrorKind::NotFound,
    }
}

fn still_running(mut running: BTreeSet<String>, lines: &str) -> BTreeSet<String> {
    let told = |line: &&str| line.contains("world_state") || line.contains("process_id");
    for line in lines.lines().filter(told) {
        let Ok(line) = serde_json::from_str::<Value>(line) else {
            continue;
        };
        let Some(event) = line.get("payload") else {
            continue;
        };
        if text(&line, "type") == Some("world_state") {
            if event.get("full").and_then(Value::as_bool) == Some(true) {
                running.clear();
            }
            let sessions = event.pointer("/state/command_sessions/sessions");
            for (id, session) in sessions.and_then(Value::as_object).into_iter().flatten() {
                if text(session, "status") == Some("Running") {
                    running.insert(id.clone());
                } else {
                    running.remove(id);
                }
            }
        } else if text(event, "type") == Some("item_completed")
            && let Some(id) = event.pointer("/item/process_id").and_then(Value::as_str)
        {
            running.remove(id);
        }
    }
    running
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
