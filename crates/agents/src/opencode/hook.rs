use serde_json::{Value, json};

use crate::hooks::{LAUNCH_MARK, Writes, heads, resumed, text};
use crate::program_turn::{OpenShell, Shown, TurnMove};
use crate::{Seen, Source};

const EVENTS: [&str; 18] = [
    IDLE,
    FAILED_1X,
    PROMPT,
    "session.created",
    "session.updated",
    STATUS_1X,
    "permission.asked",
    "permission.replied",
    "question.asked",
    "question.replied",
    "question.rejected",
    "session.execution.started",
    "session.execution.succeeded",
    FAILED_2X,
    "shell.running",
    "shell.ended",
    BEFORE,
    AFTER,
];
const IDLE: &str = "session.idle";
const PROMPT: &str = "chat.message";
const STATUS_1X: &str = "session.status";
const FAILED_1X: &str = "session.error";
const FAILED_2X: &str = "session.execution.failed";
const BEFORE: &str = "tool.execute.before";
const AFTER: &str = "tool.execute.after";
const WRITERS: [&str; 3] = ["write", "edit", "patch"];
const SHELL: &str = "shell";
const SHORT: usize = 64;
const PATH: usize = 1024;
const FILES: usize = 256;
const PROMPT_HEAD: usize = 1024;
const FAILURE: usize = 200;
const COMMAND: usize = 1024;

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

pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    if !owns(payload) {
        return None;
    }
    let name = text(payload, "type")?;
    let resumed = resumed(payload);
    Some(Seen {
        name,
        prompt: (name == PROMPT).then(|| prompt_text(payload)).flatten(),
        turn_start: false,
        session_start: resumed,
        conversation: session_id(payload),
        source: resumed.then_some(Source::Resume),
        transcript: None,
    })
}

pub(super) fn moved(payload: &Value) -> Option<TurnMove> {
    let said = || text(payload, "text").unwrap_or_default().to_owned();
    let id = || text(payload, "id").map(str::to_owned);
    match text(payload, "type")? {
        PROMPT => Some(TurnMove::Prompted),
        STATUS_1X if text(payload, "status") == Some("idle") => Some(TurnMove::Rested(said())),
        STATUS_1X => Some(TurnMove::Working),
        "session.execution.started" => Some(TurnMove::Continued),
        "session.execution.succeeded" => Some(TurnMove::Ended(said())),
        FAILED_1X | FAILED_2X => Some(TurnMove::Failed(failure(&said()))),
        "permission.asked" => Some(TurnMove::AskOpened(id()?, Shown::permission_in_terminal())),
        "question.asked" => Some(TurnMove::AskOpened(
            id()?,
            Shown::question_in_terminal(&said()),
        )),
        "permission.replied" | "question.replied" | "question.rejected" => {
            Some(TurnMove::AskClosed(id()?))
        }
        "shell.running" => Some(TurnMove::ShellOpened(OpenShell {
            id: id()?,
            command: text(payload, "command")?.to_owned(),
        })),
        "shell.ended" => Some(TurnMove::ShellClosed(id()?)),
        _ => None,
    }
}

fn failure(said: &str) -> String {
    let line = said.lines().map(str::trim).find(|line| !line.is_empty());
    line.map_or_else(
        || "OpenCode failed".to_owned(),
        |line| line.chars().take(FAILURE).collect(),
    )
}

pub(super) fn last_words(payload: &Value) -> Option<&str> {
    text(payload, "text")
        .filter(|_| text(payload, "type") == Some(IDLE))
        .filter(|words| !words.is_empty())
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
        return Writes::shell(event, BEFORE, AFTER);
    }
    if !WRITERS.contains(&tool) {
        return Writes::default();
    }
    let before = event == Some(BEFORE);
    if !before && (event != Some(AFTER) || text(payload, "status") != Some("completed")) {
        return Writes::default();
    }
    let named = text(payload, "path").into_iter();
    let files = payload
        .get("files")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str);
    let written = Writes::files(named.chain(files), text(payload, "directory"));
    if before { written.ahead() } else { written }
}

pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = heads(
        payload,
        &[
            ("type", SHORT),
            ("tool", SHORT),
            ("status", SHORT),
            ("id", SHORT),
            ("command", COMMAND),
        ],
    );
    if let Some(said) = text(payload, "text") {
        let tail = crate::closing::model_input(said);
        kept.insert("text".to_owned(), Value::from(tail));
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
    if text(payload, "type") == Some(PROMPT)
        && let Some(prompt) = prompt_text(payload)
    {
        let head: String = prompt.chars().take(PROMPT_HEAD).collect();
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
