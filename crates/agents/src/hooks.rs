//! One Signal's payload, read the same whichever Adapter's hook pushed it: the Adapter that owns
//! the payload's shape reads it, so nothing outside an Adapter probes a payload for a vendor field.

use serde_json::Value;

use crate::{Seen, agy, claude_code, codex, opencode};

/// What the supervisor reads from `payload`.
pub(crate) fn see(payload: &Value) -> Seen<'_> {
    agy::see(payload)
        .or_else(|| codex::see(payload))
        .or_else(|| opencode::see(payload))
        .unwrap_or_else(|| claude_code::see(payload))
}

#[derive(Debug, Default, PartialEq, Eq)]
pub(crate) struct Writes {
    pub(crate) paths: Vec<String>,
    pub(crate) shell: Option<Shell>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Shell {
    Started,
    Ended,
}

pub(crate) fn writes(payload: &Value) -> Writes {
    if agy::owns(payload) {
        agy::writes(payload)
    } else if codex::owns(payload) {
        codex::writes(payload)
    } else if opencode::owns(payload) {
        opencode::writes(payload)
    } else {
        claude_code::toolcall::writes(payload)
    }
}

/// `payload` with only the fields a Daemon reads, each cut where its reader cuts it (A8473m).
pub fn cut_payload(payload: &Value) -> Value {
    if agy::owns(payload) {
        agy::cut(payload)
    } else if codex::owns(payload) {
        codex::cut(payload)
    } else if opencode::owns(payload) {
        opencode::cut(payload)
    } else {
        claude_code::cut::payload(payload)
    }
}

impl crate::Shared {
    pub(crate) fn hooks_wake(&self, id: &str, payload: &serde_json::Value) -> bool {
        agy::hook::owns(payload)
            || crate::codex::owns(payload)
            || payload
                .get("hook_event_name")
                .and_then(serde_json::Value::as_str)
                == Some("SessionStart")
                && crate::rail::agent_id(id)
                    .ok()
                    .and_then(|agent| self.rail().node(agent).ok())
                    .is_some_and(|node| node.engine().as_deref() == Some("codex"))
    }
}
