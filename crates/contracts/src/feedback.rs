use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "U7210c, FB11: the owner's text, the versions line and the diagnostics as the dialog showed them."
)]
pub struct SendParams {
    pub text: String,
    #[schemars(description = "The versions line: roundup, herdr-core, the engines and macOS.")]
    pub versions: String,
    #[schemars(
        description = "FB11: what `feedback.check` answered, filed under the versions line."
    )]
    #[serde(default)]
    pub diagnostics: String,
    #[schemars(
        description = "AF4: the open Issue a draft matched; the text is posted there as a comment."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF10: what an Agent saves with `feedback.draft`.")]
pub struct DraftParams {
    #[schemars(
        description = "Free text: which roundup tool, hook or App action failed, its error text and what you were doing."
    )]
    pub text: String,
    #[schemars(
        description = "The number of an open Issue on saadshahd/roundup that matches; omit when none does."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
    #[schemars(
        description = "The roundup tool that failed, when a draft for it exists the text is added to it as a note; omit for a new draft."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub tool: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF10: the draft a `feedback.draft` call added to or made.")]
pub struct Drafted {
    pub draft: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF9: one failed call of an Agent.")]
pub struct Call {
    #[schemars(description = "Unix milliseconds.")]
    #[specta(type = specta_typescript::Number)]
    pub time: u64,
    pub agent: String,
    pub error: String,
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF10: an Agent's note on a draft.")]
pub struct Note {
    #[schemars(description = "Unix milliseconds.")]
    #[specta(type = specta_typescript::Number)]
    pub time: u64,
    pub agent: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF9, AF10, AF14: a Feedback draft, as the user's pane shows it.")]
pub struct Draft {
    pub id: String,
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
    #[schemars(description = "The tool of the failure the draft is keyed by.")]
    pub tool: String,
    pub calls: Vec<Call>,
    pub notes: Vec<Note>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF14: the Agent whose drafts the user lists; every draft when absent.")]
pub struct DraftsOf {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub agent: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF14: the draft the user reads, discards, drops or restores.")]
pub struct DraftId {
    pub draft: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF14: the drafts the user merges, the first chosen first.")]
pub struct DraftMerge {
    pub drafts: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF13: a call `rup` pending while no Daemon answered.")]
pub struct PendingCall {
    #[schemars(description = "Unix milliseconds.")]
    #[specta(type = specta_typescript::Number)]
    pub time: u64,
    pub agent: String,
    pub tool: String,
    pub error: String,
    pub input: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub engine: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub model: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF13: the pending calls `rup` hands over.")]
pub struct Failed {
    pub calls: Vec<PendingCall>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "U7210c: the Issue `gh` filed.")]
pub struct Filed {
    pub number: u32,
    pub url: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
#[schemars(description = "U7210e: whether the owner's `gh` can file an Issue.")]
pub enum Gh {
    Ready,
    Missing,
    SignedOut,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "U7210e, FB11: what the dialog needs before it offers Send.")]
pub struct Check {
    pub gh: Gh,
    #[schemars(
        description = "FB11: the Rail state and the recent Daemon log lines, redacted, as Markdown lines."
    )]
    pub diagnostics: String,
    #[schemars(
        description = "herdr-core's version from its `hello`; absent when no core answered."
    )]
    #[serde(rename = "herdrCore", default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub herdr_core: Option<String>,
}
