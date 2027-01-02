use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::OwnedGroupKey;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A block of lines in a working copy file (C7684): 1-based, inclusive.")]
pub struct SpotPlace {
    pub path: String,
    pub start: u32,
    pub end: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(tag = "kind", rename_all = "lowercase")]
#[schemars(
    description = "Where a Spot came from (C7704): the repeat scan, or a tool that posted it."
)]
pub enum SpotSource {
    Repeats,
    Tool { name: String },
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "Lines `path` `start`-`end` that a `source` points at (C7704): a tool gives a `message`, the\nrepeat scan the `other` place that holds the lines again (C7684). `stale` is true when the\nfile changed since a tool posted it."
)]
pub struct Spot {
    pub source: SpotSource,
    pub path: String,
    pub start: u32,
    pub end: u32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub message: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = SpotPlace)]
    pub other: Option<SpotPlace>,
    pub stale: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.repeatScan` returns (C7684, C7704), sorted by `path` then `start`: `complete` is false\nwhen the scan stopped at its file or time bound."
)]
pub struct ScanSpots {
    pub spots: Vec<Spot>,
    pub complete: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.spots` returns (C7704): the Spots tools posted, sorted by `path`, then `start`."
)]
pub struct Spots {
    pub spots: Vec<Spot>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "One line range of a file of the Agent's folder, with what a tool says of it (C7704)."
)]
pub struct SpotInput {
    #[schemars(description = "Relative to the Agent's folder, or absolute inside it.")]
    pub path: String,
    #[schemars(description = "First line, 1-based.")]
    pub start: u32,
    #[schemars(description = "Last line, at least `start`.")]
    pub end: u32,
    pub message: String,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "`agent.postSpots` params (C7704): `spots` replace every earlier Spot of `source`."
)]
pub struct PostSpotsParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[schemars(description = "The tool that found them, such as `oxlint` or `tests`.")]
    pub source: String,
    pub spots: Vec<SpotInput>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "`agent.spots` params (C7704): read through `group` an Agent with no Worktree (U7955a)."
)]
pub struct SpotsParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = OwnedGroupKey)]
    pub group: Option<OwnedGroupKey>,
}
