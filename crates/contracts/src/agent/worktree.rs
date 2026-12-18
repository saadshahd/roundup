//! An Agent's Worktree record and the user's own worktrees it may adopt (G2, G10, G11).
use schemars::JsonSchema;
use serde::{Deserialize, Serialize};
use specta::Type;

use super::LaunchParams;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "The git worktree Provisioning made for a node's Agent (G2, `scenarios/worktrees.md`).\n`base` is the branch that was checked out in the Project when it was made."
)]
pub struct Worktree {
    pub path: String,
    pub branch: String,
    pub base: String,
    #[schemars(
        description = "G11: the user's own git worktree the Agent started in; nothing deletes its branch or files."
    )]
    pub adopted: bool,
}
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(
    description = "G10: one git worktree of the Project's repository the user may pick for `agent.adopt`.\n`refusal` is `None` or the first failing name."
)]
pub struct Adoptable {
    pub path: String,
    pub branch: Option<String>,
    pub ahead: u32,
    pub dirty: bool,
    #[schemars(
        description = "G15: the files `git diff --stat` reports against the Base, untracked ones not counted."
    )]
    pub changed: u32,
    pub refusal: Option<String>,
}
#[derive(Clone, Debug, Serialize, Deserialize, Type, JsonSchema)]
#[schemars(description = "G10: the user's pick; `branch` is the branch the row showed.")]
pub struct AdoptParams {
    pub path: String,
    pub branch: String,
    #[schemars(
        description = "G10: the launch fields of `agent.spawn`; the App's pick sends none."
    )]
    #[serde(flatten)]
    pub launch: LaunchParams,
}
