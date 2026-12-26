use super::*;
use crate::core::here;
use crate::handoff::Takes;
use crate::spawn::SpawnRequest;
use crate::worktree::WorktreeError;

impl Agents {
    pub(super) async fn provision_branch(
        &self,
        id: &str,
        cwd: &Path,
        branch: &str,
        base: Option<&str>,
    ) -> Result<(PathBuf, Option<worktree::Worktree>), RpcError> {
        let (key, branch_name) = (id.to_owned(), branch.to_owned());
        let project_dir = self.project_dir().to_owned();
        let reused = self
            .shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                shared
                    .rail()
                    .closed_recovery_ready(Some(crate::rail::agent_id(&key)?))?;
                let existing = shared
                    .rail()
                    .tree()?
                    .into_iter()
                    .filter_map(|node| Some((node.worktree()?, node.id.clone())))
                    .find(|(existing, _)| existing.branch == branch_name);
                if let Some((existing, holder)) = existing {
                    let location = shared
                        .rail()
                        .worktree_location(crate::rail::agent_id(&holder)?)?;
                    let (git, _) = shared.git.at(location.as_ref(), &project_dir);
                    if !git.is_dir(Path::new(&existing.path)) {
                        return Err(WorktreeError::Missing(existing.path).into());
                    }
                    let shared_worktree = contracts::agent::Worktree {
                        adopted: true,
                        ..existing
                    };
                    shared.rail().set_worktree(
                        crate::rail::agent_id(&key)?,
                        &shared_worktree,
                        location.as_ref(),
                    )?;
                    return Ok(Err(PathBuf::from(shared_worktree.path)));
                }
                let owned: Vec<PathBuf> = shared
                    .rail()
                    .tree()?
                    .into_iter()
                    .filter_map(|node| Some(PathBuf::from(node.worktree()?.path)))
                    .collect();
                Ok(Ok(owned))
            })
            .await?;
        let owned = match reused {
            Ok(owned) => owned,
            Err(path) => return Ok((path, None)),
        };
        let (git, project) = (self.shared.git.clone(), self.project_dir().to_owned());
        let name = branch.to_owned();
        let gone = crate::lane::unlaned()
            .joined(move || git.unowned_worktree(&project, &name, &owned))
            .await
            .map_err(RpcError::internal)??;
        if let Some(gone) = gone {
            let record = contracts::agent::Worktree {
                path: gone.path.to_string_lossy().into_owned(),
                branch: gone.branch,
                base: gone.base,
                adopted: true,
            };
            let key = id.to_owned();
            self.shared
                .on_core(here!(), move |shared| -> Result<_, RpcError> {
                    shared
                        .rail()
                        .set_worktree(crate::rail::agent_id(&key)?, &record, None)?;
                    Ok(())
                })
                .await?;
            return Ok((gone.path, None));
        }
        let (mapped, made) = self.provision_on(id, cwd, Some(branch), base).await?;
        Ok((mapped, Some(made)))
    }

    pub async fn unpushed_note(&self, id: &str) -> Option<String> {
        let record = self.shared.worktree_on_core(id).await.ok()??;
        let (git, _) = self
            .shared
            .git
            .at(record.location.as_ref(), self.project_dir());
        let branch = record.branch.clone();
        let commits = crate::lane::unlaned()
            .joined(move || git.unpushed(&record))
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

    pub(super) async fn repeated_spawn(
        &self,
        request: &SpawnRequest,
        takes: Option<&Takes>,
    ) -> Result<Option<RailNode>, RpcError> {
        let (Some(name), Some(spawner), None) = (&request.given, &request.spawner, takes) else {
            return Ok(None);
        };
        let (name, spawner) = (name.clone(), spawner.clone());
        let (parent, branch) = (request.parent.clone(), request.branch.clone());
        self.shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                let found = {
                    let rail = shared.rail();
                    let mut found = None;
                    for node in rail.tree()? {
                        if node.kind() != NodeKind::Agent
                            || node.parent != parent
                            || node.base.name != name
                            || rail.spawner(crate::rail::agent_id(&node.id)?)?.as_ref()
                                != Some(&spawner)
                        {
                            continue;
                        }
                        let same = match &branch {
                            Some(branch) => match node.worktree() {
                                Some(worktree) => worktree.branch == *branch,
                                None => shared.runs().slot(&node.id).is_some_and(|slot| {
                                    slot.requested_branch() == Some(branch.as_str())
                                }),
                            },
                            None => shared.runs().slot(&node.id).is_some_and(|slot| {
                                slot.is_starting() && slot.requested_branch().is_none()
                            }),
                        };
                        let dead = node.terminal_id().is_none()
                            && !shared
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
                found.map(|id| shared.node(&id)).transpose()
            })
            .await
    }
}
