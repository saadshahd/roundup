use serde_json::Value;

use crate::brief::WORKSTREAM_GUIDANCE;

pub(crate) const CONTEXT_START: &str = "\n\n<roundup-context>\n";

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

/// PVA5: the `PermissionRequest` hook output that allows the call without showing the prompt.
pub fn permission_allow() -> String {
    serde_json::json!({
        "hookSpecificOutput": {
            "hookEventName": "PermissionRequest",
            "decision": {"behavior": "allow"},
        }
    })
    .to_string()
}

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
    let (guidance, context) = match context.strip_suffix(WORKSTREAM_GUIDANCE) {
        Some(context) => (WORKSTREAM_GUIDANCE, context),
        None => ("", context),
    };
    Ok(session_start_context(&format!(
        "{guidance}{brief}\n{context}"
    )))
}

pub const LEAD_IN: &str = "Follow this instruction: ";

pub fn steer_bytes(text: &str) -> Vec<u8> {
    let mut bytes = LEAD_IN.as_bytes().to_vec();
    bytes.extend(verbatim_bytes(&text.replace('\x1b', "")));
    bytes
}

pub(crate) fn verbatim_bytes(text: &str) -> Vec<u8> {
    let mut bytes = b"\x1b[200~".to_vec();
    bytes.extend_from_slice(text.as_bytes());
    bytes.extend_from_slice(b"\x1b[201~\r");
    bytes
}
