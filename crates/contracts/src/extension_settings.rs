use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use specta::Type;

use crate::extension::Capability;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "HU9: the type of a setting an Extension's manifest declares.")]
pub enum SettingKind {
    Bool,
    Count,
    Choice,
    Text,
    #[schemars(
        description = "XM6: write-only, kept in the Keychain; the page and `extension.settings` report only `set` or `not set`."
    )]
    Secret,
    #[schemars(
        description = "XM16: rows of a header name and value; each value is kept in the Keychain, write-only, and `extension.settings` reports each name as `set`."
    )]
    Headers,
    #[schemars(
        description = "XM14, XM15: a command line only the user writes; the Extension reads it only while granted `run`."
    )]
    Command,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU9: one entry of a manifest's `settings`: its default is of its `type`, and a `choice` lists\nthe values it takes."
)]
pub struct SettingDecl {
    pub name: String,
    pub label: String,
    #[serde(rename = "type")]
    pub kind: SettingKind,
    #[specta(type = specta_typescript::Unknown)]
    pub default: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub choices: Option<Vec<String>>,
    #[schemars(
        description = "The row applies only while another setting has this value; its stored value is kept\nwhile it does not."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub when: Option<SettingWhen>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU9: the value of another setting that a setting's row waits for.")]
pub struct SettingWhen {
    pub setting: String,
    #[specta(type = specta_typescript::Unknown)]
    pub equals: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU9: a declared setting with the value this Project holds for it (the default until set)."
)]
pub struct SettingValue {
    #[serde(flatten)]
    pub decl: SettingDecl,
    #[specta(type = specta_typescript::Unknown)]
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU9: `extension.settings`' params.")]
pub struct SettingsRead {
    pub dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "XM24: what the Daemon read in a `decide` answer: a stop or a screen `asks` or `reports`, a\npermission prompt gets `approve` or `hold`, and `unsure` leaves the question to the rules."
)]
pub enum DecideVerdict {
    Asks,
    Reports,
    Approve,
    Hold,
    Unsure,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "state", rename_all = "lowercase")]
#[schemars(
    description = "XM24: how the last `decide` question went since the Extension's process started. `point` is\nthe label of the point's own switch; `at` is milliseconds since the Unix epoch."
)]
pub enum LastAnswer {
    #[default]
    Unasked,
    Answered {
        #[specta(type = specta_typescript::Number)]
        at: i64,
        point: String,
        verdict: DecideVerdict,
        ms: u32,
    },
    Failed {
        #[specta(type = specta_typescript::Number)]
        at: i64,
        point: String,
        cause: String,
    },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU9: an Extension's on or off in this Project, and its settings there.")]
pub struct ExtensionSettings {
    pub dir: String,
    pub on: bool,
    #[schemars(description = "The one line its manifest gives for what it does.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub description: Option<String>,
    #[schemars(
        description = "EP5: what its manifest asks that the Mac's record does not yet grant."
    )]
    pub waiting: Vec<Capability>,
    #[schemars(
        description = "XM24: only for an Extension that is on and granted `decide`; absent otherwise."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub last_answer: Option<LastAnswer>,
    pub settings: Vec<SettingValue>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU9: `extension.setSetting`'s params.")]
pub struct SetSettingParams {
    pub dir: String,
    pub name: String,
    #[specta(type = specta_typescript::Unknown)]
    pub value: Value,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU9: `extension.setOn`'s params.")]
pub struct SetOnParams {
    pub dir: String,
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU9: what `extension.setOn` leaves for the owner: the capabilities still waiting for the\napproval (EP5), which the App asks about once; empty when the approval holds."
)]
pub struct SetOnResult {
    pub waiting: Vec<Capability>,
}
