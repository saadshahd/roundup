use super::*;
use crate::core::here;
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
                    .filter(|(existing, _)| existing.branch == branch_name);
                let mut kept = None;
                for (existing, holder) in existing {
                    let node = shared.rail().node(crate::rail::agent_id(&holder)?)?;
                    let location = shared
                        .rail()
                        .worktree_location(crate::rail::agent_id(&holder)?)?;
                    let (git, _) = shared.git.at(location.as_ref(), &project_dir);
                    if !git.is_dir(Path::new(&existing.path)) {
                        if node.terminal_id().is_none()
                            && !shared.runs().slot(&holder).is_some_and(Slot::is_starting)
                        {
                            continue;
                        }
                        return Err(WorktreeError::Missing(existing.path).into());
                    }
                    kept = Some((existing, location));
                    break;
                }
                if let Some((existing, location)) = kept {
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

    pub(super) fn repeated_spawn(
        shared: &Shared,
        rail: &crate::rail::Rail,
        request: &SpawnRequest,
        retaking: bool,
    ) -> Result<Option<String>, RpcError> {
        let (Some(name), Some(spawner), false) = (&request.given, &request.spawner, retaking)
        else {
            return Ok(None);
        };
        for node in rail.tree()? {
            if node.kind() != NodeKind::Agent
                || node.parent != request.parent
                || rail.spawner(crate::rail::agent_id(&node.id)?)?.as_ref() != Some(spawner)
            {
                continue;
            }
            let runs = shared.runs();
            let starting = runs.slot(&node.id).is_some_and(Slot::is_starting);
            if node.terminal_id().is_none() && !starting {
                continue;
            }
            let call = runs
                .agent(&node.id)
                .and_then(|agent| agent.facts.spawned.as_ref());
            if node.base.name != *name && call.is_none_or(|c| c.name.as_ref() != Some(name)) {
                continue;
            }
            let same = match (&request.branch, node.worktree()) {
                (Some(branch), Some(worktree)) => worktree.branch == *branch,
                (Some(branch), None) => call.is_some_and(|c| c.branch.as_ref() == Some(branch)),
                (None, _) => call.is_some_and(|call| {
                    call.branch.is_none()
                        && call.order == request.order
                        && call.prompt == request.spawn_prompt
                        && (starting || !call.heard)
                }),
            };
            if same {
                return Ok(Some(node.base.id));
            }
        }
        Ok(None)
    }
}
