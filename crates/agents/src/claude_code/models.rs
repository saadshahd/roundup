use contracts::agent::Extras;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

const MODELS: [(&str, &str); 4] = [
    ("fable", "Fable"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

const EFFORTS: [(&str, &str); 5] = [
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];

pub fn models() -> &'static [(&'static str, &'static str)] {
    &MODELS
}

pub fn is_full_id(id: &str) -> bool {
    let id = id.strip_suffix("[1m]").unwrap_or(id);
    let Some(rest) = id.strip_prefix("claude-") else {
        return false;
    };
    let Some((tier, version)) = rest.split_once('-') else {
        return false;
    };
    let number = |part: &str| !part.is_empty() && part.bytes().all(|b| b.is_ascii_digit());
    MODELS.iter().any(|(listed, _)| *listed == tier)
        && match version.split_once('-') {
            None => number(version),
            Some((major, minor)) => number(major) && number(minor),
        }
}

pub fn efforts() -> &'static [(&'static str, &'static str)] {
    &EFFORTS
}

pub const MODEL_VARIABLE: &str = "ANTHROPIC_MODEL";
pub const EFFORT_VARIABLE: &str = "CLAUDE_CODE_EFFORT_LEVEL";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    #[default]
    Inherit,
    Selected(contracts::agent::PermissionMode),
    Bypass,
}

impl From<Option<contracts::agent::PermissionMode>> for Permission {
    fn from(mode: Option<contracts::agent::PermissionMode>) -> Self {
        mode.map_or(Self::Inherit, Self::Selected)
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchFacts {
    pub naming_guide: Option<String>,
    pub automatic_reports: bool,
    pub permission: Permission,
    pub model: Option<String>,
    pub effort: Option<String>,
    pub mcp_off: bool,
    pub lean: Option<Lean>,
    pub start_settings: Option<serde_json::Value>,
    pub extra_dirs: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lean {
    #[serde(default)]
    pub scout: bool,
    #[serde(default)]
    pub extras: Extras,
    #[serde(default)]
    pub fresh_brief: bool,
}

impl LaunchFacts {
    pub fn env(&self) -> BTreeMap<String, String> {
        [
            (super::models::MODEL_VARIABLE, &self.model),
            (super::models::EFFORT_VARIABLE, &self.effort),
        ]
        .into_iter()
        .filter_map(|(name, value)| Some((name.to_owned(), value.clone()?)))
        .collect()
    }
}

pub fn engines() -> &'static [(&'static str, &'static str)] {
    &[("claude-code", "Claude Code")]
}

pub(super) fn permission_mode(mode: contracts::agent::PermissionMode) -> &'static str {
    use contracts::agent::PermissionMode;
    match mode {
        PermissionMode::Default => "default",
        PermissionMode::AcceptEdits => "acceptEdits",
        PermissionMode::Plan => "plan",
        PermissionMode::Auto => "auto",
    }
}

#[derive(Clone)]
pub(super) struct LaunchMode {
    pub effective: String,
    pub selected: Option<contracts::agent::PermissionMode>,
}

impl super::Launcher {
    pub fn selected_permission_mode(&self, id: &str) -> Option<contracts::agent::PermissionMode> {
        self.modes
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .and_then(|mode| mode.selected)
    }
}

pub(crate) fn quota_headroom() -> crate::auto_route::Reading {
    crate::auto_route::Reading::unknown(3.0)
}

const WINDOW_MS: i64 = 5 * 60 * 60 * 1000;
const UNIX_SECS_FLOOR: i64 = 1_000_000_000;
const UNIX_SECS_CEIL: i64 = 100_000_000_000;

pub fn quota_exhausted(payload: &serde_json::Value, now: i64) -> Option<i64> {
    (payload["hook_event_name"] == "StopFailure" && payload["error"] == "rate_limit").then(|| {
        match payload["resets_at"].as_i64() {
            Some(at) if (UNIX_SECS_FLOOR..UNIX_SECS_CEIL).contains(&at) => at * 1000,
            Some(at) => at,
            None => now + WINDOW_MS,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_are_unique_and_never_empty() {
        for table in [models(), efforts()] {
            let mut ids: Vec<_> = table.iter().map(|(id, _)| *id).collect();
            ids.sort_unstable();
            ids.dedup();
            assert_eq!(ids.len(), table.len());
            assert!(
                table
                    .iter()
                    .all(|(id, label)| !id.is_empty() && !label.is_empty())
            );
        }
    }

    #[test]
    fn u11246f_quota_exhausted_normalizes_unix_seconds_to_milliseconds() {
        let secs = 1_800_000_000_i64;
        let payload = serde_json::json!({
            "hook_event_name": "StopFailure",
            "error": "rate_limit",
            "resets_at": secs
        });
        assert_eq!(quota_exhausted(&payload, 0), Some(secs * 1000));
        let ms = secs * 1000;
        let ms_payload = serde_json::json!({
            "hook_event_name": "StopFailure",
            "error": "rate_limit",
            "resets_at": ms
        });
        assert_eq!(quota_exhausted(&ms_payload, 0), Some(ms));
        let missing = serde_json::json!({
            "hook_event_name": "StopFailure",
            "error": "rate_limit"
        });
        assert_eq!(quota_exhausted(&missing, 1234), Some(1234 + WINDOW_MS));
    }
}
