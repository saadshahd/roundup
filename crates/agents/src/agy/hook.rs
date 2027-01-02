use std::path::Path;

use contracts::Kind;
use serde_json::{Map, Value, json};

use super::transcript;
use crate::hooks::{LAUNCH_MARK, Writes, heads, resumed, text};
use crate::id::is_uuid;
use crate::program_fold::{Before, ProgramAction};
use crate::program_turn::{Shown, TurnMove};
use crate::{Seen, Source, StopRead, StopTurn};

const SHORT: usize = 64;
const LABEL: usize = 256;
const PROMPT: usize = 1024;
const PATH: usize = 1024;
const WRITERS: [&str; 2] = ["write_file", "edit_file"];
const SHELL: &str = "run_command";
const FINAL_MESSAGE: &str = "finalMessage";

const QUOTA_STOP: &str = "RESOURCE_EXHAUSTED (code 429)";

pub fn quota_exhausted(payload: &Value, now: i64) -> Option<i64> {
    (text(payload, "hookEventName") == Some("Stop")
        && text(payload, "terminationReason") == Some("ERROR")
        && text(payload, "error").is_some_and(|why| why.contains(QUOTA_STOP)))
    .then_some(now + super::limit::MARK_MS)
}

pub(crate) fn owns(payload: &Value) -> bool {
    payload.get("hookEventName").is_some_and(Value::is_string)
}

fn of_subagent(payload: &Value) -> bool {
    let id = |field| text(payload, field).filter(|id| is_uuid(id));
    id("conversationId")
        .zip(id("rootConversationId"))
        .is_some_and(|(own, root)| own != root)
}

fn works_on(payload: &Value) -> bool {
    payload.get("fullyIdle") == Some(&Value::Bool(false))
}

fn failed(payload: &Value) -> bool {
    text(payload, "terminationReason") == Some("ERROR")
}

pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    let name = text(payload, "hookEventName")?;
    let own = !of_subagent(payload);
    let resumed = resumed(payload);
    Some(Seen {
        name,
        prompt: text(payload, "lastUserInput")
            .filter(|_| own && name == "PreInvocation" && !later_model_call(payload))
            .filter(|input| !input.is_empty()),
        turn_start: own && name == "PreInvocation",
        session_start: own && name == "SessionStart",
        conversation: text(payload, "conversationId").filter(|id| own && is_uuid(id)),
        source: Some(if resumed {
            Source::Resume
        } else {
            Source::Other
        }),
        transcript: None,
    })
}

fn later_model_call(payload: &Value) -> bool {
    payload
        .get("invocationNum")
        .and_then(Value::as_u64)
        .is_some_and(|call| call > 0)
}

pub(crate) fn read_stop(payload: &Value) -> StopRead {
    if text(payload, "hookEventName") != Some("Stop") || failed(payload) || of_subagent(payload) {
        return StopRead::Off;
    }
    let continued = payload.get("continuationActive").and_then(Value::as_bool);
    match (text(payload, "conversationId"), continued) {
        (Some(conversation), Some(continued)) if is_uuid(conversation) => {
            StopRead::Turn(StopTurn {
                turn: conversation.to_owned(),
                continued,
                block: continue_with,
            })
        }
        _ => StopRead::Malformed,
    }
}

fn continue_with(reason: &str) -> Value {
    json!({ "decision": "continue", "reason": reason })
}

pub(crate) fn launch_ack(conversation: &str) -> Value {
    json!({
        "hookEventName": "SessionStart",
        "conversationId": conversation,
        LAUNCH_MARK: "resume",
    })
}

fn tool_name(payload: &Value) -> Option<&str> {
    payload.get("toolCall").and_then(|call| text(call, "name"))
}

fn tool_path(payload: &Value) -> Option<&str> {
    text(payload.get("toolCall")?.get("args")?, "Path")
}

pub(crate) fn permission_request(payload: &Value) -> Option<(&str, &Value, &Value)> {
    if text(payload, "hookEventName") != Some("PreToolUse") {
        return None;
    }
    let call = payload.get("toolCall")?;
    let tool = text(call, "name").filter(|name| !name.is_empty())?;
    let input = call.get("args").filter(|args| args.is_object())?;
    let cwd = payload.get("cwd").unwrap_or(&Value::Null);
    Some((tool, input, cwd))
}

pub fn permission_payload(rules: &super::Rules, payload: &Value) -> Option<Value> {
    if !matches!(
        super::decision(rules, payload),
        super::Settlement::AskDoor(_)
    ) {
        return None;
    }
    let (tool, input, cwd) = permission_request(payload)?;
    Some(json!({
        "hookEventName": "PreToolUse",
        "cwd": cwd,
        "toolCall": {
            "name": tool,
            "args": input,
        },
    }))
}

pub(crate) fn writes(payload: &Value) -> Writes {
    let event = text(payload, "hookEventName");
    match tool_name(payload) {
        Some(SHELL) => Writes::shell(event, "PreToolUse", "PostToolUse"),
        Some(name) if WRITERS.contains(&name) && event == Some("PostToolUse") => {
            Writes::files(tool_path(payload).into_iter(), text(payload, "cwd"))
        }
        Some(name) if WRITERS.contains(&name) && event == Some("PreToolUse") => {
            Writes::files(tool_path(payload).into_iter(), text(payload, "cwd")).ahead()
        }
        _ => Writes::default(),
    }
}

pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = heads(
        payload,
        &[
            ("hookEventName", SHORT),
            ("lastUserInput", PROMPT),
            ("conversationId", SHORT),
            ("rootConversationId", SHORT),
            ("terminationReason", SHORT),
            (LAUNCH_MARK, SHORT),
            ("error", LABEL),
        ],
    );
    if let Some(cwd) = text(payload, "cwd")
        .filter(|cwd| cwd.len() <= PATH)
        .filter(|_| tool_name(payload).is_some())
    {
        kept.insert("cwd".to_owned(), Value::from(cwd));
    }
    if let Some(name) = tool_name(payload) {
        let mut call = Map::new();
        call.insert(
            "name".to_owned(),
            Value::from(name.chars().take(SHORT).collect::<String>()),
        );
        if let Some(path) = tool_path(payload).filter(|path| path.len() <= PATH) {
            call.insert("args".to_owned(), json!({ "Path": path }));
        }
        kept.insert("toolCall".to_owned(), Value::Object(call));
    }
    if let Some(idle) = payload.get("fullyIdle").filter(|idle| idle.is_boolean()) {
        kept.insert("fullyIdle".to_owned(), idle.clone());
    }
    if let Some(call) = payload.get("invocationNum").filter(|call| call.is_u64()) {
        kept.insert("invocationNum".to_owned(), call.clone());
    }
    if let Some(message) = final_message(payload) {
        let message = crate::closing::model_input(&message);
        kept.insert(FINAL_MESSAGE.to_owned(), Value::from(message));
    }
    Value::Object(kept)
}

pub(crate) fn closing_message(payload: &Value) -> Option<&str> {
    text(payload, FINAL_MESSAGE)
}

fn final_message(payload: &Value) -> Option<String> {
    let ends = text(payload, "hookEventName") == Some("Stop");
    let path = text(payload, "transcriptPath")
        .filter(|_| ends && !failed(payload) && !of_subagent(payload))?;
    transcript::final_message(Path::new(path))
}

pub(crate) fn moved(payload: &Value) -> Option<TurnMove> {
    if of_subagent(payload) {
        return None;
    }
    match text(payload, "hookEventName")? {
        "PreInvocation" => Some(TurnMove::Working),
        "Stop" if works_on(payload) => {
            let message = text(payload, FINAL_MESSAGE)?;
            Some(TurnMove::RestedOverWork(message.to_owned()))
        }
        "Stop" if failed(payload) => {
            let why = text(payload, "error").filter(|why| !why.is_empty());
            Some(TurnMove::RestedFailed(why.unwrap_or("error").to_owned()))
        }
        "Stop" => {
            let message = text(payload, FINAL_MESSAGE).unwrap_or_default();
            Some(TurnMove::Rested(message.to_owned()))
        }
        _ => None,
    }
}

const STARTUP_AUTH_DEFER_MS: i64 = 1_000;
pub(super) const MISSED_STOP_MS: i64 = 500;

pub(crate) fn program_moved(
    before: &Before,
    report: Shown,
    blocked: Option<terminal::BlockedKind>,
) -> ProgramAction {
    let idle = || Shown::plain(Kind::Idle, "idle");
    let was_busy = matches!(before.reported, Some(Kind::Working | Kind::NeedsYou));
    match (before.shown, report.kind) {
        (_, Kind::NeedsYou) if blocked == Some(terminal::BlockedKind::Auth) && !before.worked => {
            ProgramAction::Defer(report, STARTUP_AUTH_DEFER_MS)
        }
        (_, Kind::NeedsYou) => ProgramAction::Follow(report),
        (_, Kind::Working) => ProgramAction::Follow(Shown::plain(Kind::Working, "working")),
        (Some(Kind::Working), Kind::Idle) if was_busy || before.interrupted => {
            ProgramAction::Follow(idle())
        }
        (Some(Kind::Working), Kind::Done)
            if matches!(before.reported, None | Some(Kind::Working)) =>
        {
            ProgramAction::Defer(idle(), MISSED_STOP_MS)
        }
        (Some(Kind::NeedsYou), Kind::Idle | Kind::Done) if was_busy => {
            ProgramAction::Follow(idle())
        }
        (Some(Kind::Working), Kind::Error) => {
            let why = report.label.trim();
            let why = if why.is_empty() { "error" } else { why };
            ProgramAction::Follow(Shown::plain(Kind::Error, why))
        }
        _ => ProgramAction::Ignore,
    }
}
