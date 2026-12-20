//! A9254c, SCW1: OpenCode plugin and tool-hook payloads, read once where they enter. Vendor
//! facts: opencode 1.16.2 (2026-12-09) and 2.5.1 (2026-12-13), from real runs.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::hooks::{Shell, Writes};
use crate::{Seen, Source};

const LAUNCH_MARK: &str = "roundupLaunch";

/// OpenCode plugin events this Adapter owns; only `chat.message` carries a user prompt.
const EVENTS: [&str; 6] = [
    "session.error",
    "chat.message",
    "session.created",
    "session.updated",
    BEFORE,
    AFTER,
];
const BEFORE: &str = "tool.execute.before";
const AFTER: &str = "tool.execute.after";
const WRITERS: [&str; 3] = ["write", "edit", "patch"];
const SHELL: &str = "shell";
/// An event, tool or status name.
const SHORT: usize = 64;
const PATH: usize = 1024;
const FILES: usize = 256;
/// The head of the user's text; `name::from_prompt` reads its first words.
const PROMPT: usize = 1024;

fn text<'a>(payload: &'a Value, field: &str) -> Option<&'a str> {
    payload.get(field).and_then(Value::as_str)
}

/// Whether `payload` came from OpenCode's plugin rather than another Engine's hook.
pub(crate) fn owns(payload: &Value) -> bool {
    payload.get("hook_event_name").is_none()
        && payload.get("hookEventName").is_none()
        && text(payload, "type").is_some_and(|event| EVENTS.contains(&event))
}

fn prompt_text(payload: &Value) -> Option<&str> {
    let output = payload.get("output")?;
    let role = output
        .get("message")
        .and_then(|message| text(message, "role"));
    if role.is_some_and(|role| role != "user") {
        return None;
    }
    output.get("parts")?.as_array()?.iter().find_map(|part| {
        let is_text = text(part, "type") == Some("text");
        let synthetic = part
            .get("synthetic")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        let ignored = part
            .get("ignored")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        (is_text && !synthetic && !ignored)
            .then(|| text(part, "text"))
            .flatten()
            .filter(|text| !text.is_empty())
    })
}

pub(super) fn is_session_id(id: &str) -> bool {
    let Some(rest) = id.strip_prefix("ses_") else {
        return false;
    };
    !rest.is_empty()
        && id.len() <= SHORT
        && rest
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'_' || byte == b'-')
}

fn session_id(payload: &Value) -> Option<&str> {
    payload
        .get("input")
        .and_then(|input| text(input, "sessionID"))
        .or_else(|| {
            payload
                .get("output")
                .and_then(|output| output.get("message"))
                .and_then(|message| text(message, "sessionID"))
        })
        .or_else(|| {
            payload.get("properties").and_then(|properties| {
                text(properties, "sessionID")
                    .or_else(|| properties.get("info").and_then(|info| text(info, "id")))
            })
        })
        .or_else(|| text(payload, "sessionID"))
        .filter(|id| is_session_id(id))
}

/// What the supervisor reads from one of OpenCode's payloads; `None` when it is not one.
pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    if !owns(payload) {
        return None;
    }
    let name = text(payload, "type")?;
    let resumed = text(payload, LAUNCH_MARK) == Some("resume");
    Some(Seen {
        name,
        prompt: (name == "chat.message")
            .then(|| prompt_text(payload))
            .flatten(),
        turn_start: false,
        session_start: resumed,
        conversation: session_id(payload),
        source: resumed.then_some(Source::Resume),
        transcript: None,
    })
}

pub(crate) fn launch_ack(conversation: &str) -> Value {
    json!({
        "type": "session.created",
        "sessionID": conversation,
        LAUNCH_MARK: "resume",
    })
}

pub(crate) fn writes(payload: &Value) -> Writes {
    let event = text(payload, "type");
    let tool = text(payload, "tool").unwrap_or_default();
    if tool == SHELL {
        let shell = match event {
            Some(BEFORE) => Some(Shell::Started),
            Some(AFTER) => Some(Shell::Ended),
            _ => None,
        };
        return Writes {
            paths: Vec::new(),
            shell,
        };
    }
    if event != Some(AFTER)
        || !WRITERS.contains(&tool)
        || text(payload, "status") != Some("completed")
    {
        return Writes::default();
    }
    let directory = text(payload, "directory").map(Path::new);
    let named = text(payload, "path").into_iter();
    let files = payload
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let mut paths: Vec<String> = named
        .chain(files)
        .filter_map(|path| {
            let path = Path::new(path);
            let absolute = if path.is_absolute() {
                path.to_path_buf()
            } else {
                directory.filter(|dir| dir.is_absolute())?.join(path)
            };
            Some(absolute.to_string_lossy().into_owned())
        })
        .collect();
    paths.sort();
    paths.dedup();
    Writes { paths, shell: None }
}

/// `payload` with only the fields the Daemon reads, each cut where its reader cuts it (A8473m).
pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = Map::new();
    for (field, max) in [("type", SHORT), ("tool", SHORT), ("status", SHORT)] {
        if let Some(value) = text(payload, field) {
            kept.insert(
                field.to_owned(),
                Value::from(value.chars().take(max).collect::<String>()),
            );
        }
    }
    for field in ["directory", "path"] {
        if let Some(path) = text(payload, field).filter(|path| path.len() <= PATH) {
            kept.insert(field.to_owned(), Value::from(path));
        }
    }
    if let Some(files) = payload.get("files").and_then(Value::as_array) {
        let files: Vec<Value> = files
            .iter()
            .filter_map(Value::as_str)
            .filter(|path| path.len() <= PATH)
            .take(FILES)
            .map(Value::from)
            .collect();
        kept.insert("files".to_owned(), Value::from(files));
    }
    if let Some(id) = session_id(payload) {
        kept.insert("sessionID".to_owned(), Value::from(id));
    }
    if text(payload, "type") == Some("chat.message")
        && let Some(prompt) = prompt_text(payload)
    {
        let head: String = prompt.chars().take(PROMPT).collect();
        kept.insert(
            "output".to_owned(),
            json!({
                "message": { "role": "user" },
                "parts": [{ "type": "text", "text": head }],
            }),
        );
    }
    Value::Object(kept)
}
