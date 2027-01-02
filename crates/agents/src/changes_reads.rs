use super::*;
use crate::core::here;
use crate::worktree::WorktreeError;
use contracts::agent::{CompareTarget, OwnedGroupKey};

impl Agents {
    pub(super) async fn owned_changes(
        &self,
        id: &str,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        let read = self
            .shared
            .owned_reads
            .run(id, self.read_owned_changes(id))
            .await;
        if let Err(err) = &read {
            log::warn!("agents: agent.ownedChanges {id}: {}", err.message);
        }
        read
    }

    async fn read_owned_changes(
        &self,
        id: &str,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        if self.is_workstream(id)? {
            return self.read_record(id).await;
        }
        if let Some(branch) = self.ci_branch(id)? {
            let git = self.shared.git.clone();
            let (dir, agent) = (self.shared.project_dir.clone(), id.to_owned());
            let group = crate::lane::git()
                .blocking_within(move || git.ci_branch_group(&dir, &agent, &branch))
                .await??;
            return Ok(contracts::agent::OwnedChanges {
                groups: vec![group],
            });
        }
        let (edits, starts) = self.shared.recorded_writes(id).await?;
        let git = self.shared.git.clone();
        let project = self.shared.project_dir.clone();
        let groups = crate::lane::git()
            .blocking_within(move || {
                git.for_busy_read()
                    .read_owned_groups(&project, &edits, &starts)
            })
            .await??;
        Ok(contracts::agent::OwnedChanges { groups })
    }

    fn is_workstream(&self, id: &str) -> Result<bool, RpcError> {
        Ok(matches!(
            self.shared.node(id)?.role,
            contracts::agent::Role::Workstream(_)
        ))
    }

    async fn read_record(&self, id: &str) -> Result<contracts::agent::OwnedChanges, RpcError> {
        Ok(contracts::agent::OwnedChanges {
            groups: crate::rail::record_groups(self.record_of(id).await?),
        })
    }

    async fn record_of(&self, id: &str) -> Result<Vec<crate::rail::RecordFile>, RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                state
                    .rail()
                    .changes_record(&id)
                    .map_err(|err| RpcError::new(code::INTERNAL, err.to_string()))
            })
            .await
    }

    async fn compare_record(
        &self,
        id: &str,
        path: &str,
        record: contracts::agent::CompareRecord,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        let present = self.record_of(id).await?.into_iter().any(|file| {
            file.repo == record.repo
                && file.path == path
                && file
                    .parts
                    .iter()
                    .any(|part| part.before == record.before && part.after == record.after)
        });
        if !present {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "unsafe_path: the record holds no such part",
            ));
        }
        let git = self.shared.git.clone();
        let path = path.to_owned();
        crate::lane::unlaned()
            .joined(move || {
                git.compare_record_part(
                    std::path::Path::new(&record.repo),
                    &path,
                    record.before.as_deref(),
                    record.after.as_deref(),
                )
            })
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?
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

    pub(super) async fn recorded_edits(&self, id: &str) -> Result<Vec<String>, RpcError> {
        self.shared.recorded_edits(id).await
    }

    pub(super) async fn compare_file(
        &self,
        id: &str,
        path: &str,
        to: CompareTarget,
        group: Option<OwnedGroupKey>,
        from: Option<String>,
        record: Option<contracts::agent::CompareRecord>,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        let read = self
            .read_compare_file(id, path, to, group, from, record)
            .await;
        if let Err(err) = &read {
            log::warn!("agents: agent.compareFile {id} {path}: {}", err.message);
        }
        read
    }

    async fn read_compare_file(
        &self,
        id: &str,
        path: &str,
        to: CompareTarget,
        group: Option<OwnedGroupKey>,
        from: Option<String>,
        record: Option<contracts::agent::CompareRecord>,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        if let Some(record) = record {
            return self.compare_record(id, path, record).await;
        }
        let path = path.to_owned();
        if let Some(branch) = self.ci_branch(id)? {
            let git = self.shared.git.clone();
            let (dir, agent) = (self.shared.project_dir.clone(), id.to_owned());
            return crate::lane::unlaned()
                .joined(move || git.compare_ci_file(&dir, &agent, &branch, &path))
                .await
                .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?;
        }
        let read = match group {
            Some(group) => {
                let edits = self.shared.recorded_edits(id).await?;
                let git = self.shared.git.clone();
                crate::lane::git()
                    .joined(move || {
                        git.bounded()
                            .compare_group_file(&edits, &group, &path, to, from.as_deref())
                    })
                    .await
            }
            None => {
                let git = self.shared.git.bounded();
                let worktree =
                    self.shared.worktree_on_core(id).await?.ok_or_else(|| {
                        RpcError::new(code::NOT_FOUND, format!("no_worktree: {id}"))
                    })?;
                let (git, _) = git.at(worktree.location.as_ref(), self.project_dir());
                crate::lane::unlaned()
                    .joined(move || git.compare_file(&worktree.path, &path, to))
                    .await
            }
        };
        read.map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?
    }
}

impl Shared {
    pub(crate) async fn dir_of(self: &Arc<Self>, id: &str) -> Result<String, RpcError> {
        if let Some(worktree) = self.node_on_core(id).await?.worktree() {
            return Ok(worktree.path);
        }
        let edits = self.recorded_edits(id).await?;
        let git = self.git.bounded();
        let newest = crate::lane::unlaned()
            .joined(move || git.newest_checkout(&edits))
            .await
            .map_err(|err| RpcError::from(WorktreeError::Failed(err.to_string())))?;
        Ok(newest
            .unwrap_or_else(|| self.project_dir.clone())
            .to_string_lossy()
            .into_owned())
    }

    pub(crate) async fn recorded_writes(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<(Vec<String>, crate::worktree::Starts), RpcError> {
        let id = id.to_owned();
        self.on_state(here!(), move |state| {
            state.shared().node(&id)?;
            Ok(state
                .runs()
                .agent(&id)
                .map(|agent| (agent.facts.edits(), agent.facts.starts.clone()))
                .unwrap_or_default())
        })
        .await
    }

    pub(crate) async fn recorded_edits(
        self: &Arc<Self>,
        id: &str,
    ) -> Result<Vec<String>, RpcError> {
        Ok(self.recorded_writes(id).await?.0)
    }
}

#[cfg(test)]
#[path = "changes_reads_tests.rs"]
mod tests;
