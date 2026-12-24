use super::*;
use crate::core::here;

impl Agents {
    pub(super) async fn project_set_worktrees(
        &self,
        _ctx: &Ctx,
        p: contracts::project::SetWorktrees,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let contracts::project::SetWorktrees { on, check, project } = p;
            if check.as_deref() == Some("") {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "check must not be empty",
                ));
            }
            if let Some(key) = project
                .as_deref()
                .filter(|key| self.dir.file_name().is_none_or(|own| own != *key))
            {
                let unknown = || {
                    RpcError::new(
                        code::INVALID_PARAMS,
                        format!("unknown_project: {key} is not a Project key"),
                    )
                };
                let folder = self.dir.parent().ok_or_else(unknown)?.join(key);
                let named = std::path::Path::new(key).components().count() == 1
                    && !matches!(key, "." | "..");
                let db = folder.join("project.db");
                if !named || !db.is_file() {
                    return Err(unknown());
                }
                crate::rail::merge_worktrees_in(&db, on, check)?;
                return Ok(());
            }
            let (was_on, on) = shared
                .on_core(here!(), move |shared| {
                    let current = shared.rail().get_worktrees()?;
                    let was_on = current.on;
                    let on = on.unwrap_or(was_on);
                    let check = check.or(current.check);
                    shared.rail().set_worktrees(&Worktrees { on, check })?;
                    Ok::<_, RpcError>((was_on, on))
                })
                .await?;
            if on && !was_on {
                shared.refresh_remote_later();
            }
            Ok(())
        }
    }

    pub(super) async fn project_set_machine(
        &self,
        _ctx: &Ctx,
        p: contracts::project::SetMachine,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        if let Some(name) = &p.machine {
            let listed = shared.terminals.machine_names().await?;
            if !listed.contains(name) {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!("unknown_machine: {name} is not in the Machine list"),
                ));
            }
        }
        let machine = p.machine.clone();
        shared
            .on_core(here!(), move |shared| {
                shared
                    .rail()
                    .set_machine(machine.as_deref())
                    .map_err(RpcError::from)
            })
            .await?;
        shared.git.set_machine(p.machine);
        Ok(())
    }

    pub(super) async fn project_set_mcp(
        &self,
        _ctx: &Ctx,
        p: contracts::project::Mcp,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let mcp: Mcp = p;
            shared
                .on_core(here!(), move |shared| {
                    shared.rail().set_mcp(&mcp).map_err(RpcError::from)
                })
                .await?;
            Ok(())
        }
    }

    pub(super) async fn project_set_prepared(
        &self,
        _ctx: &Ctx,
        p: contracts::project::Prepared,
    ) -> Result<(), RpcError> {
        {
            self.set_prepared(p).await?;
            Ok(())
        }
    }

    pub(super) async fn project_import_discover(
        &self,
        ctx: &Ctx,
        p: contracts::project::ImportDiscoverParams,
    ) -> Result<contracts::project::ImportDiscovery, RpcError> {
        {
            let params: contracts::project::ImportDiscoverParams = p;
            self.import_discover(ctx, params).await
        }
    }

    pub(super) async fn project_import_commit(
        &self,
        ctx: &Ctx,
        p: contracts::project::ImportCommitParams,
    ) -> Result<contracts::project::ImportResult, RpcError> {
        {
            let params: contracts::project::ImportCommitParams = p;
            self.import_commit(ctx, params).await
        }
    }

    pub(super) async fn project_prepare_directory(
        &self,
        _ctx: &Ctx,
        p: contracts::project::PrepareParams,
    ) -> Result<(), RpcError> {
        {
            let PrepareParams { path } = p;
            self.prepare_directory(&path).await?;
            Ok(())
        }
    }

    pub(super) async fn project_set_models(
        &self,
        ctx: &Ctx,
        p: contracts::project::ProjectModels,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let settings: ProjectModels = p;
            models::check_settings(&settings)?;
            shared
                .on_core(here!(), move |shared| {
                    shared.rail().set_models(&settings).map_err(RpcError::from)
                })
                .await?;
            ctx.touch(contracts::Verb::Wrote, "project:models")?;
            Ok(())
        }
    }
}
