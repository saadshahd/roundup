//! What the Agent is told at start and on a Steer: the hook reply that adds context, the Brief
//! read into it, and the bracketed-paste bytes a Steer writes.

use serde_json::Value;

use crate::brief::WORKSTREAM_GUIDANCE;

/// E3: mutable Context travels after the work text so A27's name still comes from the work.
pub(crate) const CONTEXT_START: &str = "\n\n<roundup-context>\n";

/// E3: what the `SessionStart` hook prints so Claude Code adds `text` to the model's context: the
/// vendor's own JSON, `hookSpecificOutput.additionalContext`.
pub fn session_start_context(text: &str) -> String {
    hook_context("SessionStart", text)
}

pub fn hook_context(event: &str, text: &str) -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": event,
            "additionalContext": text,
        }
    })
    .to_string()
}

/// A3516b: read the immutable Brief named by the normal Agent's start hook and add it to
/// E3's reply. The path belongs to the hook command, so vendor relaunches keep the delivery.
pub fn read_start_context(stdout: &str) -> Result<String, crate::Error> {
    let Some(path) = std::env::var_os("ROUNDUP_BRIEF_FILE") else {
        return Ok(stdout.to_owned());
    };
    let brief = std::fs::read_to_string(&path).map_err(|source| crate::Error::BriefUnreadable {
        path: path.into(),
        source,
    })?;
    let reply: Value = serde_json::from_str(stdout)?;
    let context = (reply
        .pointer("/hookSpecificOutput/additionalContext")
        .and_then(Value::as_str))
    .ok_or(crate::Error::StartContextEmpty)?;
    // P10: only fixed guidance may precede the shared Brief; identity follows its cache prefix.
    let (guidance, context) = match context.strip_suffix(WORKSTREAM_GUIDANCE) {
        Some(context) => (WORKSTREAM_GUIDANCE, context),
        None => ("", context),
    };
    Ok(session_start_context(&format!(
        "{guidance}{brief}\n{context}"
    )))
}

/// H20: typed outside the paste markers, so the model's first user message holds typed text that
/// asks it to act on the pasted block instead of treating the block as bare quoted paste.
pub const LEAD_IN: &str = "Follow this instruction: ";

/// The bytes of a Steer (H11, H20): `LEAD_IN`, then `text` as one bracketed paste, then `\r`, written
/// as `write_submitted` does. A paste followed by a pause submitted 8 of 8 times in the spike and a bare
/// `text\r` failed once, so the paste markers stay. `text` loses its `ESC` bytes, so it cannot
/// close the paste early and type what follows as keys.
pub fn steer_bytes(text: &str) -> Vec<u8> {
    let mut bytes = LEAD_IN.as_bytes().to_vec();
    bytes.extend(verbatim_bytes(&text.replace('\x1b', "")));
    bytes
}

/// A41: retain the first slash of the user's Ask while keeping H11's paste fence.
pub(crate) fn verbatim_bytes(text: &str) -> Vec<u8> {
    let mut bytes = b"\x1b[200~".to_vec();
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~\r");
    bytes
}
