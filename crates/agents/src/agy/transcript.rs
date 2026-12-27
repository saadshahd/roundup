use std::path::Path;

use serde_json::Value;

use crate::hooks::text;
use crate::log_tail;

const TAIL: u64 = 256 * 1024;

pub(super) fn final_message(transcript: &Path) -> Option<String> {
    let tail = log_tail::read(transcript, TAIL).ok()?;
    let step: Value = serde_json::from_str(tail.lines().last()?).ok()?;
    let said = text(&step, "type") == Some("PLANNER_RESPONSE")
        && text(&step, "status") == Some("DONE")
        && step.get("tool_calls").is_none();
    text(&step, "content").filter(|_| said).map(str::to_owned)
}
