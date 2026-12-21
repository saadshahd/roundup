use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use crate::extension::Capability;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "XM6: `extension.setSecret`'s params; the value is never read back.")]
pub struct SetSecretParams {
    pub dir: String,
    pub name: String,
    pub value: String,
    #[schemars(
        description = "XM16: for a `headers` setting, the header the value is for; an empty value deletes it."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub header: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "XM10: the Extension folder `extension.remove` acts on.")]
pub struct RemoveParams {
    pub dir: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "XM1: where an Extension's folder came from.")]
pub enum ExtensionSource {
    Bundled,
    Installed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "XM1: one Extension folder the All extensions tab lists.")]
pub struct ExtensionRow {
    pub dir: String,
    pub name: String,
    pub source: ExtensionSource,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub version: Option<String>,
    pub on: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    #[schemars(description = "XM9: the manifest's one line of rates and per-call times.")]
    pub value: Option<String>,
    #[schemars(
        description = "XM11: of two folders of one name, the one the bundled rule (HU29) loads."
    )]
    pub chosen: bool,
    #[serde(rename = "appWide")]
    #[schemars(
        description = "XM22: one on or off and one set of values for every Project of this Mac."
    )]
    pub app_wide: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "XM3, XM8: what `extension.stage` fetches: an npm package, a git URL or a folder, or the recorded source of the installed Extension in `dir`."
)]
pub struct StageParams {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub source: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub dir: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "XM3, XM8: a fetched Extension waiting in the staging folder, read from its manifest only; `added` is what an update asks beyond the installed one."
)]
pub struct Staged {
    pub id: String,
    pub name: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub version: Option<String>,
    pub uses: Vec<Capability>,
    pub added: Vec<Capability>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "XM5, XM8: the staged Extension `extension.install` or `update` commits.")]
pub struct CommitParams {
    pub id: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "XM2: one Extension of the index shipped in the app; `extension.available` reads it with no network."
)]
pub struct AvailableExtension {
    pub name: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub version: Option<String>,
}
