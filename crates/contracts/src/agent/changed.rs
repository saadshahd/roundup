use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
#[schemars(description = "How a Changed file differs from the Agent's Base (U2539a).")]
pub enum ChangedStatus {
    Added,
    Modified,
    Renamed,
    Deleted,
    Untracked,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The `+added -removed` line counts of one changed file, as `git diff --numstat` counts them (U7610a)."
)]
pub struct LineCounts {
    pub added: u32,
    pub removed: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One file the Agent's Worktree differs in: `line` is the 1-based first differing line in the\nworking copy (`null` for a deleted or binary file), `counts` its line counts (`null` for a\nbinary file), `blob` git's blob id of the To side (`null` for a deleted file), `from` the old\npath of a renamed file."
)]
pub struct ChangedFile {
    pub path: String,
    pub status: ChangedStatus,
    pub line: Option<u32>,
    pub counts: Option<LineCounts>,
    pub blob: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional, type = String)]
    pub from: Option<String>,
    #[schemars(description = "LR8672d: the Base's remote already holds this change.")]
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    #[specta(optional, type = bool)]
    pub landed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "What `agent.changedFiles` returns (U2539a), sorted by `path`.")]
pub struct ChangedFiles {
    pub files: Vec<ChangedFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "One repository and branch an Agent owns changes in (U7186a): `files` are the current state\nagainst `base`, the default branch, sorted by `path`."
)]
pub struct OwnedGroup {
    pub repo: String,
    #[schemars(
        description = "The top of the checkout the `files` paths are relative to (U7952a): a linked worktree's\nwhen the recorded writes sit in one, else `repo`."
    )]
    pub checkout: String,
    pub branch: String,
    pub base: String,
    #[schemars(
        description = "CHO1a: the commit `files` differ from, the Base `base` names; `agent.compareFile` reads from it."
    )]
    pub base_commit: String,
    pub files: Vec<ChangedFile>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(deny_unknown_fields)]
#[schemars(
    description = "One `OwnedGroup` (U7853a, CHO1a): the checkout folder and Base commit that\n`agent.compareFile` reads a file of, never the branch's name; `branch` only names the group."
)]
pub struct OwnedGroupKey {
    pub repo: String,
    pub branch: String,
    pub checkout: String,
    pub base_commit: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "What `agent.ownedChanges` returns (U7186a), sorted by `repo` then `branch`."
)]
pub struct OwnedChanges {
    pub groups: Vec<OwnedGroup>,
}
