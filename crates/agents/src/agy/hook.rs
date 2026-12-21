//! AY3: agy's hook payloads (camelCase JSON on stdin of a `hooks.json` command), read once where
//! they enter. Vendor facts: agy 1.5.25, 2026-12-07, from payloads recorded in a real session.

use contracts::{Kind, Status};
use serde_json::{Map, Value, json};

use std::path::Path;

use crate::hooks::{Shell, Writes};
use crate::id::is_uuid;
use crate::program_fold::{ProgramAction, blocked_label};
use crate::{Seen, Source, StopRead, StopTurn};

/// A launch's own acknowledgement of a resume: agy fires no `SessionStart` for `-r`, so the
/// Daemon makes one to stand for it.
const LAUNCH_MARK: &str = "roundupLaunch";
/// An event word, an id or a stop reason.
const SHORT: usize = 64;
/// An error shown whole.
const LABEL: usize = 256;
/// The head of the user's text; `name::from_prompt` reads its first words.
const PROMPT: usize = 1024;
const PATH: usize = 1024;
const WRITERS: [&str; 2] = ["write_file", "edit_file"];
const SHELL: &str = "run_command";

/// Whether `payload` is one agy's hook sent: it names its event as `hookEventName`.
pub(crate) fn owns(payload: &Value) -> bool {
    payload.get("hookEventName").is_some_and(Value::is_string)
}

fn text<'a>(payload: &'a Value, field: &str) -> Option<&'a str> {
    payload.get(field).and_then(Value::as_str)
}

/// What the supervisor reads from one of agy's payloads; `None` when it is not one.
pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    let name = text(payload, "hookEventName")?;
    let resumed = text(payload, LAUNCH_MARK) == Some("resume");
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

/// The Signal that stands for a resumed launch's `SessionStart`.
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

pub(crate) fn writes(payload: &Value) -> Writes {
    let event = text(payload, "hookEventName");
    match tool_name(payload) {
        Some(SHELL) => Writes {
            paths: Vec::new(),
            shell: match event {
                Some("PreToolUse") => Some(Shell::Started),
                Some("PostToolUse") => Some(Shell::Ended),
                _ => None,
            },
        },
        Some(name) if WRITERS.contains(&name) && event == Some("PostToolUse") => {
            let named = payload
                .get("toolCall")
                .and_then(|call| call.get("args"))
                .and_then(|args| text(args, "Path"))
                .map(Path::new);
            let path = named.and_then(|path| {
                if path.is_absolute() {
                    Some(path.to_path_buf())
                } else {
                    let cwd = text(payload, "cwd").map(Path::new)?;
                    cwd.is_absolute().then(|| cwd.join(path))
                }
            });
            Writes {
                paths: path
                    .map(|path| path.to_string_lossy().into_owned())
                    .into_iter()
                    .collect(),
                shell: None,
            }
        }
        _ => Writes::default(),
    }
}

/// `payload` with only the fields the Daemon reads, each cut where its reader cuts it.
pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = Map::new();
    let head = |field: &str, max: usize| {
        text(payload, field).map(|text| Value::from(text.chars().take(max).collect::<String>()))
    };
    for (field, max) in [
        ("hookEventName", SHORT),
        ("lastUserInput", PROMPT),
        ("conversationId", SHORT),
        ("terminationReason", SHORT),
        (LAUNCH_MARK, SHORT),
        ("error", LABEL),
    ] {
        if let Some(value) = head(field, max) {
            kept.insert(field.to_owned(), value);
        }
    }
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
        let path = payload
            .get("toolCall")
            .and_then(|call| call.get("args"))
            .and_then(|args| text(args, "Path"))
            .filter(|path| path.len() <= PATH);
        if let Some(path) = path {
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

/// What one Signal says agy is doing: a model call starts a turn's work, and the `Stop` that ends
/// the loop ends it, in an `error` when agy says it stopped on one. A `Stop` with background
/// tasks still running leaves the work going; a late `PreInvocation` draining from the Spool
/// while an OSC 7501 prompt holds `needs-you` leaves it open; every other event says nothing.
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

pub(crate) fn screen_asks(lines: &[String]) -> Option<String> {
    let text = lines
        .iter()
        .map(|line| line.trim_end())
        .filter(|line| {
            let line = line.trim_start();
            !line.is_empty() && !line.starts_with(['│', '╭', '╰', '─', '>', '❯'])
        })
        .collect::<Vec<_>>()
        .join("\n");
    match crate::stop_judge::rules(&text) {
        crate::stop_judge::Verdict::Asks(question) => Some(crate::stop_judge::label(&question)),
        _ => None,
    }
}

/// AY12: startup credential loading flashes `state=blocked:kind=auth` for ~15–50 ms before
/// clearing to `idle`. Defer it only before the first turn; if it persists for 1 s, open `needs-you`.
const STARTUP_AUTH_DEFER_MS: i64 = 1_000;

/// AY7, AY12: agy 1.5.27 reports permission (command, MCP tool, file edit/create), `ask_question`,
/// and sign-in prompts via OSC 7501 `state=blocked` and clears them with `state=working`
/// (answered) or `state=idle` / `state=done` (cancelled). Fail-safe: any `state=blocked` opens
/// `needs-you` (including omitted/unknown `kind` and mid-session `auth`), falling back to a
/// readable label when `msg` is empty; only a startup `kind=auth` flash (< 1 s before the first
/// turn) is suppressed, and routine reports outside `NeedsYou` change nothing.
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
        _ => ProgramAction::Ignore,
    }
}
