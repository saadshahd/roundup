//! A9254c: OpenCode plugin payloads (`chat.message`, `session.created`, `session.updated`), read
//! once where they enter. Vendor facts: opencode 1.16.2, 2026-12-09, from real TUI runs.

use serde_json::{Map, Value, json};

use crate::Seen;

/// OpenCode plugin events this Adapter owns; only `chat.message` carries a user prompt.
const EVENTS: [&str; 3] = ["chat.message", "session.created", "session.updated"];
/// An event name.
const SHORT: usize = 64;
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

/// What the supervisor reads from one of OpenCode's payloads; `None` when it is not one.
pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    if !owns(payload) {
        return None;
    }
    let name = text(payload, "type")?;
    Some(Seen {
        name,
        prompt: (name == "chat.message")
            .then(|| prompt_text(payload))
            .flatten(),
        turn_start: false,
        session_start: false,
        conversation: None,
        source: None,
        transcript: None,
    })
}

/// `payload` with only the fields the Daemon reads, each cut where its reader cuts it (A8473m).
pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = Map::new();
    if let Some(event) = text(payload, "type") {
        kept.insert(
            "type".to_owned(),
            Value::from(event.chars().take(SHORT).collect::<String>()),
        );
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
