use std::path::Path;

use serde::Deserialize;
use serde_json::{Value, json};

use super::rollout;
use crate::hooks::{LAUNCH_MARK, Writes, heads, resumed, text};
use crate::program_turn::{AgentTurn, LoggedCommand, Subagent, TurnMove};
use crate::{Seen, Source, StopRead, StopTurn};

const SHORT: usize = 64;
const PROMPT: usize = 1024;
const PATH: usize = 1024;
const PATCH: usize = 64 * 1024;
const APPLY_PATCH: &str = "apply_patch";
const SHELL: &str = "Bash";
const QUESTION: &str = "request_user_input_async";
const FOLLOW_UP: &str = "collaborationfollowup_task";
const ROLLOUT: &str = "agent_rollout";
const REACHED: &str = "reached_agent";
const PLAN: &str = "proposes_plan";
const RUNNING: &str = "running_commands";
const COMMAND_OVER: &str = "CommandOver";
const MESSAGE: &str = "last_assistant_message";
const PATCH_HEADS: [&str; 4] = [
    "*** Add File: ",
    "*** Update File: ",
    "*** Delete File: ",
    "*** Move to: ",
];

pub(crate) fn owns(payload: &Value) -> bool {
    text(payload, "hook_event_name").is_some() && text(payload, "turn_id").is_some()
}

pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    if !owns(payload) {
        return None;
    }
    let name = text(payload, "hook_event_name")?;
    let resumed = resumed(payload);
    Some(Seen {
        name,
        prompt: text(payload, "prompt")
            .filter(|_| name == "UserPromptSubmit")
            .filter(|prompt| !prompt.is_empty()),
        turn_start: name == "UserPromptSubmit",
        session_start: resumed,
        conversation: text(payload, "session_id").filter(|id| crate::id::is_uuid(id)),
        source: resumed.then_some(Source::Resume),
        transcript: None,
    })
}

pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = heads(
        payload,
        &[
            ("hook_event_name", SHORT),
            ("turn_id", SHORT),
            ("session_id", SHORT),
            ("prompt", PROMPT),
            ("tool_name", SHORT),
            ("agent_id", SHORT),
        ],
    );
    if let Some(cwd) = text(payload, "cwd")
        .filter(|cwd| cwd.len() <= PATH)
        .filter(|_| text(payload, "tool_name").is_some())
    {
        kept.insert("cwd".to_owned(), Value::from(cwd));
    }
    if text(payload, "tool_name") == Some(APPLY_PATCH)
        && let Some(command) = patch_command(payload)
    {
        let heads: Vec<&str> = command
            .lines()
            .filter(|line| PATCH_HEADS.iter().any(|head| line.starts_with(head)))
            .collect();
        let heads: String = heads.join("\n").chars().take(PATCH).collect();
        kept.insert("tool_input".to_owned(), json!({ "command": heads }));
    }
    if let Some(message) = text(payload, MESSAGE) {
        let tail = crate::closing::model_input(message);
        kept.insert(MESSAGE.to_owned(), Value::from(tail));
    }
    if let Some(path) = text(payload, "transcript_path").filter(|path| path.len() <= PATH) {
        if text(payload, "agent_id").is_some() {
            kept.insert(ROLLOUT.to_owned(), Value::from(path));
        } else {
            kept.extend(found_in_rollout(payload, Path::new(path)));
        }
    }
    if let Some(question) = accepted_question(payload) {
        let question: String = question.chars().take(PROMPT).collect();
        kept.insert(
            "tool_input".to_owned(),
            json!({ "questions": [{ "title": question }] }),
        );
    }
    Value::Object(kept)
}

fn found_in_rollout(payload: &Value, log: &Path) -> Vec<(String, Value)> {
    let found = match text(payload, "hook_event_name") {
        Some("Stop") => {
            let turn = text(payload, "turn_id").unwrap_or_default();
            let plan = rollout::proposes_plan(log, turn).then(|| (PLAN, Value::from(true)));
            let running = rollout::running_commands(log);
            let running =
                running.and_then(|list| Some((RUNNING, serde_json::to_value(list).ok()?)));
            [plan, running]
        }
        Some("PostToolUse") if text(payload, "tool_name") == Some(FOLLOW_UP) => {
            let call = text(payload, "tool_use_id").unwrap_or_default();
            let agent = rollout::agent_reached(log, call);
            [agent.map(|agent| (REACHED, Value::from(agent))), None]
        }
        _ => [None, None],
    };
    let found = found.into_iter().flatten();
    found.map(|(key, value)| (key.to_owned(), value)).collect()
}

pub(crate) fn running(payload: &Value) -> Option<Vec<LoggedCommand>> {
    Vec::deserialize(payload.get(RUNNING)?).ok()
}

fn accepted_question(payload: &Value) -> Option<&str> {
    let asked = text(payload, "tool_name") == Some(QUESTION)
        && text(payload, "hook_event_name") == Some("PostToolUse");
    let questions = payload.get("tool_input")?.get("questions")?.as_array()?;
    text(questions.first()?, "title").filter(|_| asked)
}

pub(crate) fn moved(payload: &Value) -> Option<TurnMove> {
    let event = text(payload, "hook_event_name")?;
    if let Some(agent) = text(payload, "agent_id") {
        return match event {
            "SubagentStart" | "PreToolUse" => Some(TurnMove::AgentOpened(Subagent {
                id: agent.to_owned(),
                turn: AgentTurn::On(text(payload, "turn_id")?.to_owned()),
                log: text(payload, ROLLOUT)?.into(),
            })),
            "SubagentStop" => Some(TurnMove::AgentClosed {
                id: agent.to_owned(),
                turn: text(payload, "turn_id")?.to_owned(),
            }),
            _ => None,
        };
    }
    match event {
        "UserPromptSubmit" => Some(TurnMove::Prompted),
        "PreToolUse" => Some(TurnMove::Continued),
        "PostToolUse" => accepted_question(payload)
            .map(|ask| TurnMove::Asked(ask.to_owned()))
            .or_else(|| text(payload, REACHED).map(|id| TurnMove::AgentResumed(id.to_owned()))),
        "Stop" => {
            let message = text(payload, MESSAGE).unwrap_or_default().to_owned();
            Some(match payload.get(PLAN) {
                Some(_) => TurnMove::Planned(message),
                None => TurnMove::Ended(message),
            })
        }
        COMMAND_OVER => Some(TurnMove::CommandClosed(
            text(payload, "command_id")?.to_owned(),
        )),
        _ => None,
    }
}

pub(crate) fn agent_event(payload: &Value) -> bool {
    owns(payload) && text(payload, "agent_id").is_some()
}

pub(crate) fn agent_over(agent: &Subagent) -> Option<Value> {
    rollout::ended_turn(agent).map(|turn| {
        json!({
            "hook_event_name": "SubagentStop",
            "turn_id": turn,
            "agent_id": agent.id,
        })
    })
}

pub(crate) fn command_over(command: &LoggedCommand) -> Option<Value> {
    rollout::command_ended(command).then(
        || json!({ "hook_event_name": COMMAND_OVER, "turn_id": "", "command_id": command.id }),
    )
}

pub(super) fn last_words(payload: &Value) -> Option<&str> {
    text(payload, MESSAGE)
        .filter(|_| text(payload, "hook_event_name") == Some("Stop"))
        .filter(|words| !words.is_empty())
}

pub(crate) fn read_stop(payload: &Value) -> StopRead {
    if text(payload, "hook_event_name") != Some("Stop") {
        return StopRead::Off;
    }
    let continued = payload.get("stop_hook_active").and_then(Value::as_bool);
    match (text(payload, "turn_id"), continued) {
        (Some(turn), Some(continued)) if !turn.is_empty() && turn.len() <= SHORT => {
            StopRead::Turn(StopTurn {
                turn: turn.to_owned(),
                continued,
                block,
            })
        }
        _ => StopRead::Malformed,
    }
}

fn block(reason: &str) -> Value {
    json!({ "decision": "block", "reason": reason })
}

pub(crate) fn launch_ack(conversation: &str) -> Value {
    json!({
        "hook_event_name": "SessionStart",
        "turn_id": "launch",
        "session_id": conversation,
        LAUNCH_MARK: "resume",
    })
}

fn patch_command(payload: &Value) -> Option<&str> {
    payload.get("tool_input")?.get("command")?.as_str()
}

pub(crate) fn writes(payload: &Value) -> Writes {
    let event = text(payload, "hook_event_name");
    match text(payload, "tool_name") {
        Some(SHELL) => Writes::shell(event, "PreToolUse", "PostToolUse"),
        Some(APPLY_PATCH) if matches!(event, Some("PreToolUse" | "PostToolUse")) => {
            let named = patch_command(payload)
                .unwrap_or_default()
                .lines()
                .filter_map(|line| PATCH_HEADS.iter().find_map(|head| line.strip_prefix(head)))
                .map(str::trim);
            let files = Writes::files(named, text(payload, "cwd"));
            if event == Some("PreToolUse") {
                files.ahead()
            } else {
                files
            }
        }
        _ => Writes::default(),
    }
}
