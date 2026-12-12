//! A9254c: the OpenCode plugin's payload, read once where it enters. Vendor facts: opencode 2.5.1,
//! 2026-12-12, from a real TUI run: the server hook `ctx.session.hook("prompt")` admits the user's
//! text as `event.prompt.text`; the plugin pipes `{type, prompt}` to `rup signal`.

use serde_json::{Map, Value, json};

use crate::Seen;

/// The one event this Adapter owns: the plugin's `prompt` hook.
const EVENT: &str = "prompt";
/// The head of the user's text; `name::from_prompt` reads its first words.
const PROMPT: usize = 1024;

fn text<'a>(payload: &'a Value, field: &str) -> Option<&'a str> {
    payload.get(field).and_then(Value::as_str)
}

/// Whether `payload` came from OpenCode's plugin rather than another Engine's hook.
pub(crate) fn owns(payload: &Value) -> bool {
    payload.get("hook_event_name").is_none()
        && payload.get("hookEventName").is_none()
        && text(payload, "type") == Some(EVENT)
}

fn prompt_text(payload: &Value) -> Option<&str> {
    text(payload.get("prompt")?, "text").filter(|text| !text.is_empty())
}

/// What the supervisor reads from one of OpenCode's payloads; `None` when it is not one.
pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    if !owns(payload) {
        return None;
    }
    Some(Seen {
        name: EVENT,
        prompt: prompt_text(payload),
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
    kept.insert("type".to_owned(), json!(EVENT));
    if let Some(prompt) = prompt_text(payload) {
        let head: String = prompt.chars().take(PROMPT).collect();
        kept.insert("prompt".to_owned(), json!({ "text": head }));
    }
    Value::Object(kept)
}
