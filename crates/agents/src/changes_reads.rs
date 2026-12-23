use super::*;
use crate::worktree::WorktreeError;
use contracts::agent::{CompareTarget, OwnedGroupKey};

impl Agents {
    pub(super) async fn owned_changes(
        &self,
        id: &str,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        self.shared
            .owned_reads
            .run(id, self.read_owned_changes(id))
            .await
    }

    async fn read_owned_changes(
        &self,
        id: &str,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        if let Some(branch) = self.ci_branch(id)? {
            let git = self.shared.git.clone();
            let (dir, agent) = (self.shared.project_dir.clone(), id.to_owned());
            let group = crate::lane::git()
                .blocking(move || git.ci_branch_group(&dir, &agent, &branch))
                .await?;
            return Ok(contracts::agent::OwnedChanges {
                groups: vec![group],
            });
        }
        let (edits, starts) = self.shared.recorded_writes(id)?;
        let git = self.shared.git.bounded();
        let project = self.shared.project_dir.clone();
        let groups = crate::lane::git()
            .blocking(move || git.owned_groups_since(&project, &edits, &starts))
            .await;
        Ok(contracts::agent::OwnedChanges { groups })
    }

    fn ci_branch(&self, id: &str) -> Result<Option<String>, RpcError> {
        Ok(match self.shared.node(id)?.role {
            contracts::agent::Role::Agent(agent) => agent
                .place
                .map(|contracts::agent::Place::GithubCi { branch, .. }| branch),
            _ => None,
        })
    }

    pub(super) async fn dir_of(&self, id: &str) -> Result<String, RpcError> {
        self.shared.dir_of(id).await
    }

    pub(super) fn recorded_edits(&self, id: &str) -> Result<Vec<String>, RpcError> {
        self.shared.recorded_edits(id)
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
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
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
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

#[cfg(test)]
#[path = "changes_reads_tests.rs"]
mod tests;
