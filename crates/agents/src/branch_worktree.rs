use super::*;
use crate::handoff::Takes;
use crate::spawn::SpawnRequest;
use crate::worktree::WorktreeError;

impl Agents {
    /// HU8: the Worktree on `branch` for `id`, whatever the Project's `worktrees` setting. A
    /// Worktree an Agent already holds on `branch` is the node's too, and comes back with no
    /// `made` value, so a failed start discards nothing that is shared.
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(super) async fn provision_branch(
        &self,
        id: &str,
        cwd: &Path,
        branch: &str,
        base: Option<&str>,
    ) -> Result<(PathBuf, Option<worktree::Worktree>), RpcError> {
        self.shared
            .rail()
            .closed_recovery_ready(Some(crate::rail::agent_id(id)?))?;
        let existing = self
            .shared
            .rail()
            .tree()?
            .into_iter()
            .filter_map(|node| Some((node.worktree()?, node.id.clone())))
            .find(|(existing, _)| existing.branch == branch);
        if let Some((existing, holder)) = existing {
            let location = self
                .shared
                .rail()
                .worktree_location(crate::rail::agent_id(&holder)?)?;
            let (git, _) = self.shared.git.at(location.as_ref(), self.project_dir());
            if !git.is_dir(Path::new(&existing.path)) {
                return Err(WorktreeError::Missing(existing.path).into());
            }
            let shared = contracts::agent::Worktree {
                adopted: true,
                ..existing
            };
            self.shared.rail().set_worktree(
                crate::rail::agent_id(id)?,
                &shared,
                location.as_ref(),
            )?;
            return Ok((PathBuf::from(shared.path), None));
        }
        let owned: Vec<PathBuf> = self
            .shared
            .rail()
            .tree()?
            .into_iter()
            .filter_map(|node| Some(PathBuf::from(node.worktree()?.path)))
            .collect();
        let (git, project) = (self.shared.git.clone(), self.project_dir().to_owned());
        let name = branch.to_owned();
        let gone =
            tokio::task::spawn_blocking(move || git.unowned_worktree(&project, &name, &owned))
                .await
                .map_err(RpcError::internal)??;
        if let Some(gone) = gone {
            let record = contracts::agent::Worktree {
                path: gone.path.to_string_lossy().into_owned(),
                branch: gone.branch,
                base: gone.base,
                adopted: true,
            };
            self.shared
                .rail()
                .set_worktree(crate::rail::agent_id(id)?, &record, None)?;
            return Ok((gone.path, None));
        }
        let (mapped, made) = self.provision_on(id, cwd, Some(branch), base).await?;
        Ok((mapped, Some(made)))
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub async fn unpushed_note(&self, id: &str) -> Option<String> {
        let record = self.shared.worktree_of(id).ok()??;
        let (git, _) = self
            .shared
            .git
            .at(record.location.as_ref(), self.project_dir());
        let branch = record.branch.clone();
        let commits = tokio::task::spawn_blocking(move || git.unpushed(&record))
            .await
            .ok()?
            .ok()?;
        if commits.is_empty() {
            return None;
        }
        let shown: Vec<String> = commits
            .iter()
            .take(5)
            .map(|(short, subject)| format!("{short} {subject}"))
            .collect();
        let rest = commits.len().saturating_sub(5);
        let more = if rest > 0 {
            format!("; {rest} more")
        } else {
            String::new()
        };
        Some(format!("Unpushed on {branch}: {}{more}.", shown.join("; ")))
    }

    pub(super) fn repeated_spawn(
        &self,
        request: &SpawnRequest,
        takes: Option<&Takes>,
    ) -> Result<Option<RailNode>, RpcError> {
        let (Some(name), Some(spawner), None) = (&request.given, &request.spawner, takes) else {
            return Ok(None);
        };
        let found = {
            let rail = self.shared.rail();
            let mut found = None;
            for node in rail.tree()? {
                if node.kind() != NodeKind::Agent
                    || node.parent != request.parent
                    || node.base.name != *name
                    || rail.spawner(crate::rail::agent_id(&node.id)?)?.as_ref() != Some(spawner)
                {
                    continue;
                }
                let same =
                    match &request.branch {
                        Some(branch) => match node.worktree() {
                            Some(worktree) => worktree.branch == *branch,
                            None => self.shared.runs().slot(&node.id).is_some_and(|slot| {
                                slot.requested_branch() == Some(branch.as_str())
                            }),
                        },
                        None => self.shared.runs().slot(&node.id).is_some_and(|slot| {
                            slot.is_starting() && slot.requested_branch().is_none()
                        }),
                    };
                let dead = node.terminal_id().is_none()
                    && !self
                        .shared
                        .runs()
                        .slot(&node.id)
                        .is_some_and(|slot| slot.is_starting());
                if same && !dead {
                    found = Some(node.id.clone());
                    break;
                }
            }
            found
        };
        found.map(|id| self.shared.node(&id)).transpose()
    }
}
