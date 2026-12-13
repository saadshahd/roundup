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
#[schemars(description = "AF1: what an Agent saves with `feedback.draft`.")]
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
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF1: an Agent's saved draft, as the user's dialog shows it.")]
pub struct Draft {
    pub text: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub issue: Option<u64>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "AF2: the Agent whose draft the user reads or discards.")]
pub struct DraftOf {
    pub agent: String,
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
