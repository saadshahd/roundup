use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "A PR or an Issue by its number in the Project's repository.")]
pub struct Number {
    pub number: i32,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
pub struct SetBodyParams {
    pub number: i32,
    pub body: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[serde(rename_all = "lowercase")]
pub enum State {
    Open,
    Closed,
    Merged,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Pr {
    pub number: u32,
    pub url: String,
    pub title: String,
    pub body: String,
    pub state: State,
    pub draft: bool,
    #[schemars(description = "Auto-merge is enabled.")]
    #[serde(rename = "autoMerge")]
    pub auto_merge: bool,
    #[schemars(description = "The head commit.")]
    pub head: String,
    #[serde(rename = "mergedAt")]
    pub merged_at: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
pub struct Issue {
    pub number: u32,
    pub url: String,
    pub title: String,
    pub body: String,
    pub state: State,
    pub labels: Vec<String>,
    #[serde(rename = "stateReason")]
    pub state_reason: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU26: open a PR from `head` into `base`.")]
pub struct PrCreateParams {
    pub head: String,
    pub base: String,
    pub title: String,
    pub body: String,
    #[schemars(
        description = "HU98: labels to set in the creating call; one the repository lacks is left out and named in the answer."
    )]
    #[serde(default)]
    pub labels: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU98: the PR `github.prCreate` opened and the labels asked for that the repository lacks."
)]
pub struct PrCreated {
    #[serde(flatten)]
    pub pr: Pr,
    #[serde(rename = "missingLabels")]
    pub missing_labels: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "HU26: a branch by name.")]
pub struct BranchParams {
    pub branch: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "HU26: what the repository's rules ask of a change that lands on a branch."
)]
pub struct BranchRules {
    #[schemars(description = "A rule requires a PR to change the branch.")]
    #[serde(rename = "requiresPr")]
    pub requires_pr: bool,
    #[schemars(description = "The checks that must pass first.")]
    #[serde(rename = "requiredChecks")]
    pub required_checks: Vec<String>,
    #[schemars(description = "The merge methods the PR rule allows; empty when it names none.")]
    #[serde(rename = "mergeMethods")]
    pub merge_methods: Vec<String>,
}
