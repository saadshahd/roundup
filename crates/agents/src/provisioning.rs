use super::*;
use crate::core::{State, here};
use crate::worktree_wiring::real_paths;

impl Agents {
    #[async_recursion::async_recursion]
    pub(super) async fn provision_worktree(
        &self,
        id: &str,
        cwd: &Path,
    ) -> Result<Option<(PathBuf, worktree::Worktree)>, RpcError> {
        let planning = std::time::Instant::now();
        let key = id.to_owned();
        let (on, prepared) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                state
                    .rail()
                    .closed_recovery_ready(Some(crate::rail::agent_id(&key)?))?;
                let on = state.rail().get_worktrees()?.on;
                let prepared = if on {
                    state.shared().prepared_mode()?
                } else {
                    None
                };
                Ok((on, prepared))
            })
            .await?;
        if !on {
            worktree::spawn_trace(id, "plan", planning);
            return Ok(None);
        }
        if let Some(prepared) = prepared {
            return self.assign_prepared(id, cwd, prepared).await.map(Some);
        }
        self.provision_on(id, cwd, None, None).await.map(Some)
    }

    pub(super) async fn provision_on(
        &self,
        id: &str,
        cwd: &Path,
        branch: Option<&str>,
        base: Option<&str>,
    ) -> Result<(PathBuf, worktree::Worktree), RpcError> {
        let project = self.project_dir().to_owned();
        let key = id.to_owned();
        let (roots, elsewhere) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let roots = worktree_roots_of(state.shared())?;
                state.rail().resource_node(crate::rail::agent_id(&key)?)?;
                Ok((roots, clone_machine_of(state, &key)?))
            })
            .await?;
        let (real_project, real_cwd) = real_paths(&self.shared.git, &project, cwd, &roots)?;
        let step = self.shared.git.for_spawn_step();
        let (git, plan_project, plan_id) = (step.clone(), project.clone(), id.to_owned());
        let unbounded = self.shared.git.clone();
        let branch = branch.map(str::to_owned);
        let from = base.map(str::to_owned);
        let planning = std::time::Instant::now();
        let plan = crate::lane::unlaned()
            .joined(move || match elsewhere {
                Some(machine) => {
                    unbounded.plan_in_clone(&plan_project, machine, &plan_id, branch.as_deref())
                }
                None => git.plan_from(&plan_project, &plan_id, branch.as_deref(), from.as_deref()),
            })
            .await
            .map_err(RpcError::internal)?;
        let mut plan = worktree::spawn_stage(id, "plan", planning, plan)?;
        let spare = match plan.worktree.location {
            None => self.shared.claim_spare().await,
            Some(_) => None,
        };
        if let Some(spare) = &spare {
            plan.worktree.path.clone_from(spare);
        }
        let (key, marking) = (id.to_owned(), plan.clone());
        let marked = self
            .shared
            .on_state(here!(), move |state| {
                state
                    .rail()
                    .mark_worktree_provisioning(crate::rail::agent_id(&key)?, &marking)
            })
            .await;
        if let Err(err) = marked {
            if let Some(spare) = &spare {
                self.shared.release_spare(spare);
            }
            return Err(err.into());
        }
        let ((git, repo), provisioning_plan) = (
            step.at(plan.worktree.location.as_ref(), &project),
            plan.clone(),
        );
        let taken = spare.clone();
        let made = match crate::lane::unlaned()
            .joined(move || match &taken {
                Some(spare) => git.provision_from(&repo, &provisioning_plan, spare),
                None => git.provision(&repo, &provisioning_plan),
            })
            .await
            .map_err(RpcError::internal)?
        {
            Ok(made) => {
                if let Some(spare) = &spare {
                    self.shared.consume_spare(spare);
                }
                made
            }
            Err(err) => {
                if let Some(spare) = &spare {
                    self.shared.consume_spare(spare);
                }
                let ((git, recovery_project), recovery_plan) = (
                    step.renewed()
                        .at(plan.worktree.location.as_ref(), self.project_dir()),
                    plan.clone(),
                );
                if crate::lane::unlaned()
                    .joined(move || git.recover(&recovery_project, &recovery_plan))
                    .await
                    .map_err(RpcError::internal)?
                    .is_ok()
                {
                    let key = id.to_owned();
                    self.shared
                        .on_state(here!(), move |state| {
                            state.rail().clear_worktree(crate::rail::agent_id(&key)?)
                        })
                        .await?;
                }
                self.shared.keep_spares_later();
                return Err(err);
            }
        };
        let (made_on, _) = self
            .shared
            .git
            .at(made.location.as_ref(), self.project_dir());
        let mapped = match worktree::map_cwd(&real_project, &real_cwd, &made.path) {
            Some(mapped) if made_on.is_dir(&mapped) => mapped,
            _ => {
                self.discard_worktree(id, made).await;
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "cwd_not_in_worktree: {} is not in the fresh worktree",
                        cwd.display()
                    ),
                ));
            }
        };
        Ok((mapped, made))
    }

    pub(super) fn worktree_roots(&self) -> Result<Vec<PathBuf>, RpcError> {
        worktree_roots_of(&self.shared)
    }
}

fn worktree_roots_of(shared: &Shared) -> Result<Vec<PathBuf>, RpcError> {
    Ok(shared
        .rail()
        .tree()?
        .iter()
        .filter_map(|node| node.worktree())
        .map(|worktree| PathBuf::from(worktree.path))
        .collect())
}

fn clone_machine_of(state: &State<'_>, id: &str) -> Result<Option<Option<String>>, RpcError> {
    let rail = state.rail();
    let (agent, folder) = (
        rail.machine(crate::rail::agent_id(id)?),
        rail.get_machine()?,
    );
    Ok((agent != folder).then_some(agent))
}
