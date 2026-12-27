use serde_json::Value;

use crate::hooks::text;
use crate::log_tail;
use crate::program_turn::OpenAgent;

const TAIL: u64 = 64 * 1024;

pub(crate) fn over(agent: &OpenAgent) -> bool {
    log_tail::read(&agent.log, TAIL).is_ok_and(|tail| turn_is_over(&tail, &agent.turn))
}

fn turn_is_over(tail: &str, turn: &str) -> bool {
    let mut states = tail.lines().rev().filter_map(state).peekable();
    states.peek().is_some_and(|(over, _)| *over)
        && states.any(|(over, ended)| over && ended == turn)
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
