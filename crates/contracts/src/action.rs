use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum ArgType {
    String,
    Integer,
    Boolean,
    Choice,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One `key=value` argument of an action. `min` and `max` hold for an integer, `options` for a choice."
)]
pub struct ActionArg {
    pub key: String,
    #[serde(rename = "type")]
    pub kind: ArgType,
    #[serde(default)]
    pub required: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub min: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Option<specta_typescript::Number>)]
    pub max: Option<i64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = Vec<String>)]
    pub options: Option<Vec<String>>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "NA5: one row of `action.list`. `cause` says why an unavailable action cannot run now."
)]
pub struct ActionRow {
    pub name: String,
    pub label: String,
    pub keys: String,
    pub args: Vec<ActionArg>,
    pub available: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub cause: Option<String>,
    #[schemars(
        description = "UA1: `user` for an action an Extension declared; absent on the App's own rows."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub source: Option<String>,
    #[schemars(
        description = "HU61: the one-line summary of an Extension's `rup` command; absent on every other row."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub summary: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "UA2, UA6: an Extension that failed to load or run; `cause` names the file, action or rule."
)]
pub struct ExtensionProblem {
    pub extension: String,
    pub cause: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "One `key=value` pair, in the order the caller gave it.")]
pub struct ActionPair {
    pub key: String,
    pub value: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU137: `action.list`. `extensionsOnly` lists only the Extension commands and never asks the App."
)]
pub struct ListParams {
    #[serde(
        default,
        rename = "extensionsOnly",
        skip_serializing_if = "Option::is_none"
    )]
    #[specta(optional, type = bool)]
    pub extensions_only: Option<bool>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "`action.run`: run the action `name` once with `args`.")]
pub struct RunParams {
    pub name: String,
    #[serde(default)]
    pub args: Vec<ActionPair>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum RunStatus {
    Done,
    Awaiting,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "NA3: `done`, or `awaiting` when the action opened a confirm or a prompt for the user to finish."
)]
pub struct RunResult {
    pub status: RunStatus,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[schemars(description = "JR18: what an Extension's `rup` command says to its caller.")]
    pub say: Option<String>,
}
