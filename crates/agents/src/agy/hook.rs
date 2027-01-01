use contracts::{Kind, Status};
use serde_json::{Map, Value, json};

use crate::hooks::{LAUNCH_MARK, Writes, heads, resumed, text};
use crate::id::is_uuid;
use crate::program_fold::{ProgramAction, blocked_label};
use crate::{Seen, Source, StopRead, StopTurn};

const SHORT: usize = 64;
const LABEL: usize = 256;
const PROMPT: usize = 1024;
const PATH: usize = 1024;
const WRITERS: [&str; 2] = ["write_file", "edit_file"];
const SHELL: &str = "run_command";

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

pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    let name = text(payload, "hookEventName")?;
    let resumed = resumed(payload);
    Some(Seen {
        name,
        prompt: text(payload, "lastUserInput")
            .filter(|_| name == "PreInvocation" && !later_model_call(payload))
            .filter(|input| !input.is_empty()),
        turn_start: name == "PreInvocation",
        session_start: name == "SessionStart",
        conversation: text(payload, "conversationId").filter(|id| is_uuid(id)),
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
    if text(payload, "hookEventName") != Some("Stop")
        || text(payload, "terminationReason") == Some("ERROR")
    {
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
    Value::Object(kept)
}

pub(crate) fn moved(current: Option<Kind>, payload: &Value) -> Option<(Kind, String)> {
    match text(payload, "hookEventName")? {
        "PreInvocation" if current == Some(Kind::NeedsYou) => None,
        "PreInvocation" => Some((Kind::Working, "working".to_owned())),
        "Stop" if payload.get("fullyIdle") == Some(&Value::Bool(false)) => None,
        "Stop" if text(payload, "terminationReason") == Some("ERROR") => {
            let why = text(payload, "error").filter(|why| !why.is_empty());
            Some((Kind::Error, why.unwrap_or("error").to_owned()))
        }
        "Stop" => Some((Kind::Idle, "idle".to_owned())),
        _ => None,
    }
}

fn status_row(line: &str) -> bool {
    line.starts_with(['○', '◔', '◑', '◕', '●'])
        && line[line.chars().next().map_or(0, char::len_utf8)..]
            .trim_start()
            .starts_with("Context")
}

pub(crate) fn closing_text(lines: &[String]) -> String {
    lines
        .iter()
        .map(|line| line.trim_end())
        .filter(|line| {
            let line = line.trim_start();
            !line.is_empty()
                && !line.starts_with(['│', '╭', '╰', '─', '>', '❯'])
                && !status_row(line)
        })
        .collect::<Vec<_>>()
        .join("\n")
}

pub(crate) fn screen_asks(lines: &[String]) -> Option<String> {
    let text = closing_text(lines);
    match crate::stop_judge::rules(&text) {
        crate::stop_judge::Verdict::Asks(question) => Some(crate::stop_judge::label(&question)),
        _ => None,
    }
}

const STARTUP_AUTH_DEFER_MS: i64 = 1_000;

pub(super) const MISSED_STOP_MS: i64 = 10_000;

pub(crate) fn program_moved(
    current: Option<Kind>,
    worked: bool,
    status: Status,
    blocked: Option<terminal::BlockedKind>,
) -> ProgramAction {
    match (current, status.kind, blocked) {
        (_, Kind::NeedsYou, Some(terminal::BlockedKind::Auth)) if !worked => ProgramAction::Defer {
            kind: Kind::NeedsYou,
            label: blocked_label(status.label, blocked),
            defer_ms: STARTUP_AUTH_DEFER_MS,
        },
        (_, Kind::NeedsYou, _) => {
            ProgramAction::Move(Kind::NeedsYou, blocked_label(status.label, blocked))
        }
        (Some(Kind::NeedsYou), Kind::Working, _) => {
            ProgramAction::Move(Kind::Working, "working".to_owned())
        }
        (Some(Kind::NeedsYou), Kind::Idle | Kind::Done, _) => {
            ProgramAction::Move(Kind::Idle, "idle".to_owned())
        }
        (Some(Kind::Working), Kind::Error, _) => {
            let why = status.label.trim();
            ProgramAction::Move(
                Kind::Error,
                if why.is_empty() { "error" } else { why }.to_owned(),
            )
        }
        (Some(Kind::Working), Kind::Done, _) => ProgramAction::Defer {
            kind: Kind::Idle,
            label: "idle".to_owned(),
            defer_ms: MISSED_STOP_MS,
        },
        _ => ProgramAction::Ignore,
    }
}
