//! A36: the Models and Efforts Claude Code takes as `--model` and `--effort`. Outside this
//! module an id is opaque (P4); only the tables below know what it means. Read on
//! `claude --version` 2.1.296 from `claude --help` and https://code.claude.com/docs/en/model-config.

use contracts::agent::Extras;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// `(id, label)`: an alias Claude Code resolves to the latest Model of its family.
const MODELS: [(&str, &str); 4] = [
    ("fable", "Fable"),
    ("opus", "Opus"),
    ("sonnet", "Sonnet"),
    ("haiku", "Haiku"),
];

/// `(id, label)`: `claude --help` lists these for `--effort`.
const EFFORTS: [(&str, &str); 5] = [
    ("low", "Low"),
    ("medium", "Medium"),
    ("high", "High"),
    ("xhigh", "Extra high"),
    ("max", "Max"),
];

/// A36: the Models this Adapter offers, as `(id, label)`.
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

/// A36: the Efforts this Adapter offers, as `(id, label)`.
pub fn efforts() -> &'static [(&'static str, &'static str)] {
    &EFFORTS
}

/// A36: the variables the placement call pins; an Agent launch pins in argv only.
pub const MODEL_VARIABLE: &str = "ANTHROPIC_MODEL";
pub const EFFORT_VARIABLE: &str = "CLAUDE_CODE_EFFORT_LEVEL";

/// The permission mode one launch runs in. Bypass wins over any set mode (U3801).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Permission {
    /// No mode was chosen: Claude Code runs in the mode its own settings name.
    #[default]
    Inherit,
    /// U3801: the user's choice for this launch.
    Selected(contracts::agent::PermissionMode),
    /// YOLO: bypass every permission prompt.
    Bypass,
}

impl From<Option<contracts::agent::PermissionMode>> for Permission {
    fn from(mode: Option<contracts::agent::PermissionMode>) -> Self {
        mode.map_or(Self::Inherit, Self::Selected)
    }
}

/// What one launch of an Agent is started with: A36's Model and Effort (`None` is passed to
/// nothing, so the user's own Claude Code default applies), its permission, MCP and lean choices.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LaunchFacts {
    /// P9: fixed when this vendor session launches, never reread by its MCP server.
    pub naming_guide: Option<String>,
    pub automatic_reports: bool,
    pub permission: Permission,
    pub model: Option<String>,
    pub effort: Option<String>,
    /// M2219: launch with no roundup MCP server; false (the default) keeps it.
    pub mcp_off: bool,
    /// LC2, LC4, LC7: a child a Door or an Agent started launches lean; `None` is an Agent the
    /// user started, which keeps the user's full setup (LC6). A Door is always lean.
    pub lean: Option<Lean>,
    /// ST1, ST2: what the starter sent with `agent.spawn`, merged into the `--settings` file.
    pub start_settings: Option<serde_json::Value>,
    /// SD1, SD2: the folders the starter named, each a further `--add-dir`.
    pub extra_dirs: Vec<String>,
}

/// What distinguishes a lean child within its Role, kept in the Project's data folder beside its
/// settings so that every resume launches the same.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lean {
    /// LC4: a scout, not a worker.
    #[serde(default)]
    pub scout: bool,
    /// LC7, LC8: the extras its Door named.
    #[serde(default)]
    pub extras: Extras,
    /// LC8: the next launch applies a changed Brief, so it passes `--system-prompt-snapshot off`.
    #[serde(default)]
    pub fresh_brief: bool,
}

impl LaunchFacts {
    /// The variables that pin a set value for the placement call, which is no Agent.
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

/// U3802: the implemented engine's opaque identity and display label.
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

/// The selected launch choice is retained only for internal restarts of this Agent.
#[derive(Clone)]
pub(super) struct LaunchMode {
    pub effective: String,
    pub selected: Option<contracts::agent::PermissionMode>,
}

impl super::Launcher {
    /// Internal restarts preserve an explicit user choice; public launch calls use their own.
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

pub fn quota_exhausted(payload: &serde_json::Value, now: i64) -> Option<i64> {
    (payload["hook_event_name"] == "StopFailure" && payload["error"] == "rate_limit")
        .then(|| payload["resets_at"].as_i64().unwrap_or(now + WINDOW_MS))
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
}
