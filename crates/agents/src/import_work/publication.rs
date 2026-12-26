use super::*;
use crate::worktree_wiring::{real_paths, reconcile_closed_between};

impl Agents {
    pub(crate) async fn import_conversation(
        &self,
        source: &str,
        revision: &str,
        now_ms: i64,
        resume: Option<&Ctx>,
        _vendor: bool,
    ) -> Result<(String, String), RpcError> {
        let key = source.to_owned();
        let closed = self
            .shared
            .on_core(here!(), move |shared| {
                shared.rail().closed_source(&key).map_err(RpcError::from)
            })
            .await?;
        if let Some((workstream, agent, true)) = closed {
            return Ok((workstream, agent));
        }
        let listed = {
            let worktrees = self
                .shared
                .git
                .registered_worktrees(self.project_dir())
                .unwrap_or_default()
                .into_iter()
                .map(|(path, _)| path)
                .collect::<Vec<_>>();
            let found = self
                .launcher
                .list_saved(self.project_dir(), &worktrees, (now_ms, i64::MAX))
                .await?;
            let candidate = found
                .candidates
                .into_iter()
                .find(|c| c.source == source && c.revision == revision)
                .ok_or_else(|| {
                    RpcError::conflict("source changed since preview; Refresh to try again")
                })?;
            Some(crate::claude_code::ImportCandidate {
                source: candidate.source,
                title: candidate.title,
                cwd: candidate.cwd,
                last_activity_ms: candidate.last_activity_ms,
                revision: candidate.revision,
            })
        };
        let project = self.project_dir().to_owned();
        let launcher = self.launcher.clone();
        let (src, rev) = (source.to_owned(), revision.to_owned());
        let (candidate, bytes) = crate::lane::unlaned()
            .joined(move || launcher.read_import_snapshot(&project, &src, &rev, now_ms, listed))
            .await
            .map_err(RpcError::internal)??;
        let cwd = self.project_dir().join(&candidate.cwd);
        self.prepare_closed(source, &candidate.title, &cwd, &bytes, resume)
            .await
    }

    pub(crate) async fn prepare_closed(
        &self,
        source: &str,
        title: &str,
        cwd: &Path,
        conversation: &[u8],
        resume: Option<&Ctx>,
    ) -> Result<(String, String), RpcError> {
        let _lifecycle = self.shared.door_lifecycle.write().await;
        let key = source.to_owned();
        let seen = self
            .shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                let rail = shared.rail();
                let found = rail.closed_source(&key)?;
                rail.closed_recovery_ready(None)?;
                Ok(found)
            })
            .await?;
        if let Some((workstream, agent, published)) = seen {
            return if published {
                Ok((workstream, agent))
            } else {
                Err(RpcError::conflict("source preparation is still pending"))
            };
        }
        let (_, real_cwd) = real_paths(&self.shared.git, self.project_dir(), cwd, &[])?;
        let (key, name) = (source.to_owned(), title.to_owned());
        let ids = self
            .shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .reserve_closed(&key, &name)
                    .map_err(RpcError::from)
            })
            .await?;
        let outcome = async {
            let effective =
                if let Some((mapped, made)) = self.provision_worktree(&ids.1, &real_cwd).await? {
                    let key = ids.1.clone();
                    self.shared
                        .on_core(here!(), move |shared| -> Result<_, RpcError> {
                            shared.rail().set_worktree(
                                crate::rail::agent_id(&key)?,
                                &contracts::agent::Worktree {
                                    path: made.path.to_string_lossy().into_owned(),
                                    branch: made.branch,
                                    base: made.base,
                                    adopted: false,
                                },
                                made.location.as_ref(),
                            )?;
                            Ok(())
                        })
                        .await?;
                    mapped
                } else {
                    real_cwd
                };
            let (id, ownership) = self
                .launcher
                .prepare_conversation(&effective, conversation)?;
            let (key, owned) = (source.to_owned(), ownership.clone());
            self.shared
                .on_core(here!(), move |shared| {
                    shared
                        .rail()
                        .closed_copy(&key, &owned)
                        .map_err(RpcError::from)
                })
                .await?;
            self.launcher.write_conversation(&ownership)?;
            let (key, node, at) = (
                source.to_owned(),
                ids.1.clone(),
                effective.to_string_lossy().into_owned(),
            );
            self.shared
                .on_core(here!(), move |shared| -> Result<_, RpcError> {
                    shared
                        .rail()
                        .save_conversation(crate::rail::agent_id(&node)?, &id, &at)?;
                    shared.rail().publish_closed(&key)?;
                    Ok(())
                })
                .await?;
            Ok::<_, RpcError>(effective)
        }
        .await;
        let effective = match outcome {
            Ok(effective) => effective,
            Err(error) => {
                let (shared, launcher, dir, source) = (
                    Arc::clone(&self.shared),
                    self.launcher.clone(),
                    self.dir.clone(),
                    source.to_owned(),
                );
                let recovery = crate::lane::unlaned()
                    .joined(move || reconcile_closed_between(&shared, &dir, &launcher, &source))
                    .await
                    .map_err(RpcError::internal)?;
                if let Err(recovery) = recovery {
                    return Err(RpcError::internal(format!(
                        "{}; recovery refused: {}",
                        error.message, recovery.message
                    )));
                }
                return Err(error);
            }
        };
        let copies = self
            .shared
            .on_core(here!(), |shared| {
                shared.rail().closed_copies().map_err(RpcError::from)
            })
            .await?;
        for (key, ownership) in copies {
            if key == source {
                match self.launcher.finish_conversation(&ownership) {
                    Ok(()) => {
                        let key = source.to_owned();
                        self.shared
                            .on_core(here!(), move |shared| {
                                shared
                                    .rail()
                                    .release_closed_copy(&key)
                                    .map_err(RpcError::from)
                            })
                            .await?;
                    }
                    Err(error) => log::warn!(
                        "agents: {source}: copy ownership release deferred: {}",
                        error.message
                    ),
                }
            }
        }
        if let Err(error) = self.retain_worktree(&ids.1).await {
            log::warn!(
                "agents: {}: ownership release deferred: {}",
                ids.1,
                error.message
            );
        }
        if let Some(ctx) = resume {
            self.resume_conversation(
                ctx,
                &ids.1,
                Resumption {
                    ack_bound: RESUME_ACK_BOUND,
                    conversation: Some((source, &effective.to_string_lossy())),
                    fork: false,
                    prompt: None,
                    tells_own_stop: true,
                    publication: RailPublication::Immediate,
                    mode: None,
                    permission_mode: None,
                    size: self.default_terminal_size(),
                },
            )
            .await?;
        }
        Ok(ids)
    }
}
