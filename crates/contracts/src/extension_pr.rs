use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(description = "HU148: the one state of a linked pull request.")]
pub enum PrStanding {
    #[schemars(description = "Checks run, or the pull request is healthy and not merged yet.")]
    Waiting,
    #[schemars(description = "A required check failed.")]
    Failed,
    #[schemars(description = "The pull request conflicts with its base.")]
    Conflicts,
    #[schemars(description = "The base requires an up-to-date branch and this one is not.")]
    Behind,
    #[schemars(description = "A reviewer on GitHub asked for changes on this head.")]
    Changes,
    #[schemars(description = "HU149: the pull request merged.")]
    Merged,
    #[schemars(description = "HU149: the pull request closed with no merge.")]
    Closed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU148: a required check that failed, with the link to its run.")]
pub struct FailedCheck {
    pub name: String,
    pub link: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "camelCase")]
#[schemars(
    description = "HU148: what the Daemon knows of a Todo's linked pull request. `passed`, `failed` and `running` name the base's required checks (every check when it requires none); `changes` links each review that asked for changes and that its reviewer has not replaced."
)]
pub struct PrReport {
    pub number: u32,
    pub head: String,
    pub state: PrStanding,
    pub approved: bool,
    pub passed: Vec<String>,
    pub failed: Vec<FailedCheck>,
    pub running: Vec<String>,
    pub changes: Vec<String>,
    #[schemars(description = "HU149: when the pull request merged, on `merged` only.")]
    #[serde(default, skip_serializing_if = "Option::is_none")]
    #[specta(optional)]
    pub merged_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU27: a pushed branch whose pull request roundup opens. `title` and `body` are the landing\nstep's own summary of the change and quote no Todo thread."
)]
pub struct ReadyChange {
    pub branch: String,
    pub base: String,
    pub title: String,
    pub body: String,
}
