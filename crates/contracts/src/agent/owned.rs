use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::OwnedGroupKey;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(
    description = "What the Agent's own Worktree is compared as, against the remote's main (U7672a): everything\nin its folder now, or its commits only."
)]
pub enum CompareTarget {
    #[default]
    Tree,
    Branch,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "The Agent's changed-file list: the remote's main against its Worktree's `to` (U7672a)."
)]
pub struct ChangedFilesParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    #[serde(default)]
    #[specta(optional, type = CompareTarget)]
    pub to: CompareTarget,
    #[schemars(
        description = "U7955a: read the checkout of this owned group instead of the Worktree (see `CompareFileParams`)."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = OwnedGroupKey)]
    pub group: Option<OwnedGroupKey>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "Select one relative path in an Agent's Worktree (U2540a) and the `to` it is compared as. With\n`group` the path is read in that group's checkout instead, as Changes lists it (U7853a); an\nAgent with no Worktree is read only this way, and `to` stays `tree`."
)]
pub struct CompareFileParams {
    #[serde(deserialize_with = "crate::agent::agent_id::deserialize")]
    #[schemars(schema_with = "crate::agent::agent_id::schema")]
    #[specta(type = String)]
    pub id: String,
    pub path: String,
    #[serde(default)]
    #[specta(optional, type = CompareTarget)]
    pub to: CompareTarget,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = OwnedGroupKey)]
    pub group: Option<OwnedGroupKey>,
    #[schemars(
        description = "CHO1h: the path the file had in the Base (`ChangedFile.from`), so a group read needs no diff."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub from: Option<String>,
    #[schemars(
        description = "WHC3b: read one part of a Workstream's record, read from stored blobs, with no checkout."
    )]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = CompareRecord)]
    pub record: Option<CompareRecord>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "WHC3b: a listed part by its repository and the blob ids of its two sides; `null` is a side where the file did not exist."
)]
pub struct CompareRecord {
    pub repo: String,
    pub before: Option<String>,
    pub after: Option<String>,
}
