//! A9254b: Codex's hook payloads (snake_case JSON on stdin of a `hooks` command), read once where
//! they enter. Vendor facts: codex-cli 0.174.0, 2026-12-09, from payloads recorded in a real
//! session. A Codex Signal carries the first prompt for naming only; CA3's fold leaves Status and
//! Kind untouched.

use std::path::Path;

use serde_json::{Map, Value, json};

use crate::hooks::{Shell, Writes};
use crate::{Seen, Source, StopRead, StopTurn};

/// An event word or turn id.
const SHORT: usize = 64;
/// The head of the user's text; `name::from_prompt` reads its first words.
const PROMPT: usize = 1024;
const PATH: usize = 1024;
const PATCH: usize = 64 * 1024;
const APPLY_PATCH: &str = "apply_patch";
const LAUNCH_MARK: &str = "roundupLaunch";
const SHELL: &str = "Bash";
const PATCH_HEADS: [&str; 4] = [
    "*** Add File: ",
    "*** Update File: ",
    "*** Delete File: ",
    "*** Move to: ",
];

fn text<'a>(payload: &'a Value, field: &str) -> Option<&'a str> {
    payload.get(field).and_then(Value::as_str)
}

/// Whether `payload` is one Codex's hook sent: it names its event as `hook_event_name` and carries
/// Codex's `turn_id` (Claude Code carries `prompt_id` instead).
pub(crate) fn owns(payload: &Value) -> bool {
    text(payload, "hook_event_name").is_some() && text(payload, "turn_id").is_some()
}

/// What the supervisor reads from one of Codex's payloads; `None` when it is not one.
pub(crate) fn see(payload: &Value) -> Option<Seen<'_>> {
    if !owns(payload) {
        return None;
    }
    let name = text(payload, "hook_event_name")?;
    let resumed = text(payload, LAUNCH_MARK) == Some("resume");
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

/// `payload` with only the fields the Daemon reads, each cut where its reader cuts it.
pub(crate) fn cut(payload: &Value) -> Value {
    let mut kept = Map::new();
    for (field, max) in [
        ("hook_event_name", SHORT),
        ("turn_id", SHORT),
        ("session_id", SHORT),
        ("prompt", PROMPT),
        ("tool_name", SHORT),
    ] {
        if let Some(value) = text(payload, field) {
            kept.insert(
                field.to_owned(),
                Value::from(value.chars().take(max).collect::<String>()),
            );
        }
    }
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
    Value::Object(kept)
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
        Some(SHELL) => Writes {
            paths: Vec::new(),
            shell: match event {
                Some("PreToolUse") => Some(Shell::Started),
                Some("PostToolUse") => Some(Shell::Ended),
                _ => None,
            },
        },
        Some(APPLY_PATCH) if event == Some("PostToolUse") => {
            let cwd = text(payload, "cwd").map(Path::new);
            let mut paths: Vec<String> = patch_command(payload)
                .unwrap_or_default()
                .lines()
                .filter_map(|line| {
                    let named = PATCH_HEADS
                        .iter()
                        .find_map(|head| line.strip_prefix(head))?
                        .trim();
                    let path = Path::new(named);
                    let absolute = if path.is_absolute() {
                        path.to_path_buf()
                    } else {
                        cwd.filter(|dir| dir.is_absolute())?.join(path)
                    };
                    Some(absolute.to_string_lossy().into_owned())
                })
                .collect();
            paths.sort();
            paths.dedup();
            Writes { paths, shell: None }
        }
        _ => Writes::default(),
    }
}
