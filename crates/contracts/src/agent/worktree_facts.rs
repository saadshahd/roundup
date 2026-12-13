use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(
    description = "NR10: only `Complete` carries a concluded required-check set; every other state keeps\n`checks` empty so it never reads as passing."
)]
pub enum WorktreeEvidenceState {
    Complete,
    #[schemars(description = "A required check is pending or none is required.")]
    Incomplete,
    #[schemars(description = "The PR head moved while the checks were read.")]
    StaleHead,
    #[schemars(description = "The forge read failed in a way that does not say why.")]
    Unknown,
    #[schemars(description = "No usable `gh`, login, GitHub remote or answer in time.")]
    Unavailable,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeCheckConclusion {
    Passed,
    Failed,
    Skipped,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct WorktreeRequiredCheck {
    pub name: String,
    pub conclusion: WorktreeCheckConclusion,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct WorktreeEvidence {
    pub state: WorktreeEvidenceState,
    #[schemars(
        description = "WF8928g: the read is older than the last ask, or names a head the branch has left."
    )]
    pub stale: bool,
    #[schemars(
        description = "`host/owner/name`, so two repositories sharing a PR number stay distinct."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub repository: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub head: Option<String>,
    pub checks: Vec<WorktreeRequiredCheck>,
    #[schemars(description = "Seconds since the Unix epoch.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
    #[schemars(description = "Changes whenever the repository, PR, head or check set does.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub revision: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Optional forge checks, independent of an Agent's Kind or local git state."
)]
pub struct WorktreeCi {
    pub state: WorktreeCiState,
    #[schemars(description = "WF8928g: the read is older than the last ask.")]
    pub stale: bool,
    #[schemars(
        description = "WF8928g: when GitHub last answered, in seconds since the Unix epoch."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum WorktreeCiState {
    Passed,
    Failed,
    Running,
    NoCi,
    Conflicts,
    Error,
    Unknown,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A positive forge PR number, optionally retained after a failed refresh.")]
pub struct WorktreePr {
    #[specta(type = specta_typescript::Number)]
    pub number: std::num::NonZeroU64,
    #[schemars(description = "WF8928g: the read is older than the last ask.")]
    pub stale: bool,
    #[schemars(description = "U7371a: `gh`'s `isDraft`. Omitted when `gh` did not say.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = bool)]
    pub draft: Option<bool>,
    #[schemars(
        description = "WF8928g: when GitHub last answered, in seconds since the Unix epoch."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = specta_typescript::Number)]
    pub read_at: Option<u64>,
    #[schemars(
        description = "U7371d: the pull's `html_url`, an `https` GitHub address. Omitted when GitHub gave none."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub url: Option<String>,
}
