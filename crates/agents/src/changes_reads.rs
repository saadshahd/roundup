//! U7186a, U2540a: the reads the Changes view makes of an Agent's files: what it owns against its
//! default branch, and one file compared with its Base.

use super::*;
use crate::worktree::WorktreeError;
use contracts::agent::{CompareTarget, OwnedGroupKey};

impl Agents {
    /// U7186a: what the Agent's recorded file writes leave changed against the default branch.
    pub(super) async fn owned_changes(
        &self,
        id: &str,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        if let Some(branch) = self.ci_branch(id)? {
            let git = self.shared.git.clone();
            let (dir, agent) = (self.shared.project_dir.clone(), id.to_owned());
            let group =
                tokio::task::spawn_blocking(move || git.ci_branch_group(&dir, &agent, &branch))
                    .await
                    .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))??;
            return Ok(contracts::agent::OwnedChanges {
                groups: vec![group],
            });
        }
        let (edits, starts) = self.shared.recorded_writes(id)?;
        let git = self.shared.git.bounded();
        let project = self.shared.project_dir.clone();
        let groups =
            tokio::task::spawn_blocking(move || git.owned_groups_since(&project, &edits, &starts))
                .await
                .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?;
        Ok(contracts::agent::OwnedChanges { groups })
    }

    /// HU19: the branch a CI Agent pushed, which its Changes read in place of a Worktree.
    fn ci_branch(&self, id: &str) -> Result<Option<String>, RpcError> {
        Ok(match self.shared.node(id)?.role {
            contracts::agent::Role::Agent(agent) => agent
                .place
                .map(|contracts::agent::Place::GithubCi { branch, .. }| branch),
            _ => None,
        })
    }

    /// LH25: the folder of a Rail node.
    pub(super) async fn dir_of(&self, id: &str) -> Result<String, RpcError> {
        self.shared.dir_of(id).await
    }

    /// The absolute paths the Agent's file-writing tool calls recorded.
    pub(super) fn recorded_edits(&self, id: &str) -> Result<Vec<String>, RpcError> {
        self.shared.recorded_edits(id)
    }

    /// U2540a: read one comparison within the assigned Worktree, or (U7853a) within the checkout
    /// of the owned `group`, which an Agent with no Worktree is read through.
    pub(super) async fn compare_file(
        &self,
        id: &str,
        path: &str,
        to: CompareTarget,
        group: Option<OwnedGroupKey>,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        let path = path.to_owned();
        if let Some(branch) = self.ci_branch(id)? {
            let git = self.shared.git.clone();
            let (dir, agent) = (self.shared.project_dir.clone(), id.to_owned());
            return tokio::task::spawn_blocking(move || {
                git.compare_ci_file(&dir, &agent, &branch, &path)
            })
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?;
        }
        let git = self.shared.git.bounded();
        let read = match group {
            Some(group) => {
                let (edits, starts) = self.shared.recorded_writes(id)?;
                tokio::task::spawn_blocking(move || {
                    git.compare_group_file(&edits, &group, &path, to, &starts)
                })
                .await
            }
            None => {
                let worktree = self
                    .shared
                    .worktree_of(id)?
                    .ok_or_else(|| RpcError::new(code::NOT_FOUND, format!("no_worktree: {id}")))?;
                let (git, _) = git.at(worktree.location.as_ref(), self.project_dir());
                tokio::task::spawn_blocking(move || git.compare_file(&worktree.path, &path, to))
                    .await
            }
        };
        read.map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?
    }
}

impl Shared {
    /// LH25: the folder of a Rail node: its Worktree record, else the linked git worktree of its
    /// newest recorded write, else the Project folder.
    pub(crate) async fn dir_of(&self, id: &str) -> Result<String, RpcError> {
        if let Some(worktree) = self.node(id)?.worktree() {
            return Ok(worktree.path);
        }
        let edits = self.recorded_edits(id)?;
        let git = self.git.bounded();
        let newest = tokio::task::spawn_blocking(move || git.newest_checkout(&edits))
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?;
        Ok(newest
            .unwrap_or_else(|| self.project_dir.clone())
            .to_string_lossy()
            .into_owned())
    }

    /// U8041a: the recorded edits with the start commit of each checkout they sit in.
    pub(crate) fn recorded_writes(
        &self,
        id: &str,
    ) -> Result<(Vec<String>, crate::worktree::Starts), RpcError> {
        self.node(id)?;
        Ok(self
            .runs()
            .agent(id)
            .map(|agent| (agent.facts.edits(), agent.facts.starts.clone()))
            .unwrap_or_default())
    }

    pub(crate) fn recorded_edits(&self, id: &str) -> Result<Vec<String>, RpcError> {
        Ok(self.recorded_writes(id)?.0)
    }
}
