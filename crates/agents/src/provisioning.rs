//! G2: making an Agent's Worktree as it starts.
use super::*;
use crate::worktree_wiring::real_paths;

impl Agents {
    /// When the Project's `worktrees` setting is on, make a Worktree for `id` (G2) and map `cwd`
    /// into it; `None` when the setting is off, so `run_agent` uses `cwd` unchanged. Any failure
    /// retains its ownership record when cleanup cannot safely remove the new Worktree.
    pub(super) async fn provision_worktree(
        &self,
        id: &str,
        cwd: &Path,
    ) -> Result<Option<(PathBuf, worktree::Worktree)>, RpcError> {
        let planning = std::time::Instant::now();
        self.shared
            .rail()
            .closed_recovery_ready(Some(crate::rail::agent_id(id)?))?;
        if !self.shared.rail().get_worktrees()?.on {
            worktree::spawn_trace(id, "plan", planning);
            return Ok(None);
        }
        if let Some(prepared) = self.prepared_mode()? {
            return self.assign_prepared(id, cwd, prepared).await.map(Some);
        }
        self.provision_on(id, cwd, None).await.map(Some)
    }

    pub(super) async fn provision_on(
        &self,
        id: &str,
        cwd: &Path,
        branch: Option<&str>,
    ) -> Result<(PathBuf, worktree::Worktree), RpcError> {
        let project = self.project_dir().to_owned();
        let (real_project, real_cwd) = real_paths(&self.shared.git, &project, cwd)?;
        self.shared
            .rail()
            .resource_node(crate::rail::agent_id(id)?)?;
        let elsewhere = self.clone_machine(id)?;
        let step = self.shared.git.for_spawn_step();
        let (git, plan_project, plan_id) = (step.clone(), project.clone(), id.to_owned());
        // MC88: a clone or fetch runs past a spawn step's budget, so its runner has none.
        let unbounded = self.shared.git.clone();
        let branch = branch.map(str::to_owned);
        let planning = std::time::Instant::now();
        let mut plan = tokio::task::spawn_blocking(move || match elsewhere {
            Some(machine) => {
                unbounded.plan_in_clone(&plan_project, machine, &plan_id, branch.as_deref())
            }
            None => git.plan_on(&plan_project, &plan_id, branch.as_deref()),
        })
        .await
        .map_err(RpcError::internal)??;
        worktree::spawn_trace(id, "plan", planning);
        // A Spare Worktree is of the Project's own folder.
        let spare = match plan.worktree.location {
            None => self.shared.claim_spare(),
            Some(_) => None,
        };
        if let Some(spare) = &spare {
            plan.worktree.path.clone_from(spare);
        }
        if let Err(err) = self
            .shared
            .rail()
            .mark_worktree_provisioning(crate::rail::agent_id(id)?, &plan)
        {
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
        let made = match tokio::task::spawn_blocking(move || match &taken {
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
                if tokio::task::spawn_blocking(move || {
                    git.recover(&recovery_project, &recovery_plan)
                })
                .await
                .map_err(RpcError::internal)?
                .is_ok()
                {
                    self.shared
                        .rail()
                        .clear_worktree(crate::rail::agent_id(id)?)?;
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

    /// MC88: the Machine `id` starts on (`None` for this Mac) when it is not its Project folder's,
    /// so its Worktree is made in a clone there; `None` when it starts where the folder is.
    fn clone_machine(&self, id: &str) -> Result<Option<Option<String>>, RpcError> {
        let rail = self.shared.rail();
        let (agent, folder) = (
            rail.machine(crate::rail::agent_id(id)?),
            rail.get_machine()?,
        );
        Ok((agent != folder).then_some(agent))
    }
}
