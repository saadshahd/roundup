use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

pub const MAX_ENTRIES: usize = 12;

pub const MAX_TOOLTIP_WORDS: usize = 5;

pub const MAX_MADE: usize = 12;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What a link is for.")]
pub enum LinkKind {
    #[serde(rename = "pr")]
    Pr,
    #[serde(rename = "tracker")]
    Tracker,
    #[serde(rename = "dev-server")]
    DevServer,
    #[serde(rename = "asked")]
    Asked,
    #[serde(rename = "file")]
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One link of the header: a full URL and a tooltip of a few words. A `file` entry (LH28) holds\n`path` and an optional `line` in place of the URL: as the turn names it when the call answers,\nthe resolved absolute path once the Daemon keeps it."
)]
pub struct LinkEntry {
    pub kind: LinkKind,
    #[serde(default)]
    pub url: String,
    pub tooltip: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub line: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "An Agent's link set, the shape the side call answers and `agent.links` returns."
)]
pub struct LinkSet {
    pub entries: Vec<LinkEntry>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.linksHeader` takes (LH30): the App's `Links header` preference."
)]
pub struct LinksHeaderParams {
    pub on: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "The `agent.links` event: Agent `id` now holds `set`.")]
pub struct LinksEvent {
    pub id: String,
    pub set: LinkSet,
}

#[must_use]
#[allow(clippy::expect_used)]
pub fn schema() -> String {
    serde_json::to_string(&schemars::schema_for!(LinkSet)).expect("a schema serialises")
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "LH19: what an item the Agent made for the user is.")]
pub enum MadeKind {
    Pad,
    File,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "LH19: one item an Agent made for the user to read. `id` is what the App opens it by: a Pad's\nname or a Deliverable's id."
)]
pub struct MadeItem {
    pub kind: MadeKind,
    pub id: String,
    pub title: String,
}
