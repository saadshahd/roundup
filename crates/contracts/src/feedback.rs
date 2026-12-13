//! U7210c to U7210e, FB11 (`scenarios/send-feedback.md`): Send feedback… files an Issue through the
//! owner's `gh`; the dialog asks first whether `gh` can.
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

/// U7210c, FB11: the owner's text, the versions line and the diagnostics as the dialog showed them.
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SendParams {
    pub text: String,
    /// The versions line: roundup, herdr-core, the engines and macOS.
    pub versions: String,
    /// FB11: what `feedback.check` answered, filed under the versions line.
    #[serde(default)]
    pub diagnostics: String,
    /// AF4: the open Issue a draft matched; the text is posted there as a comment.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
}

/// AF1: what an Agent saves with `feedback.draft`.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct DraftParams {
    /// Free text: which roundup tool, hook or App action failed, its error text and what you were doing.
    pub text: String,
    /// The number of an open Issue on saadshahd/roundup that matches; omit when none does.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
}

/// AF1: an Agent's saved draft, as the user's dialog shows it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Draft {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
}

/// AF2: the Agent whose draft the user reads or discards.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct DraftOf {
    pub agent: String,
}

/// U7210c: the Issue `gh` filed.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Filed {
    pub number: u32,
    pub url: String,
}

/// U7210e: whether the owner's `gh` can file an Issue.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "kebab-case")]
pub enum Gh {
    Ready,
    Missing,
    SignedOut,
}

/// U7210e, FB11: what the dialog needs before it offers Send.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Check {
    pub gh: Gh,
    /// FB11: the Rail state and the recent Daemon log lines, redacted, as Markdown lines.
    pub diagnostics: String,
    /// herdr-core's version from its `hello`; absent when no core answered.
    #[serde(rename = "herdrCore", default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub herdr_core: Option<String>,
}
