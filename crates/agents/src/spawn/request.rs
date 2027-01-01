use super::*;
use crate::core::here;

impl Agents {
    pub(crate) async fn spawn_request(
        &self,
        ctx: &Ctx,
        mut params: SpawnParams,
    ) -> Result<SpawnRequest, RpcError> {
        let size = self.check_spawner(ctx, &mut params).await?;
        self.read_relative_cwd(ctx, &mut params).await?;
        check_pin(params.pin.as_ref())?;
        let by_agent = ctx.actor.kind == ActorKind::Agent;
        let mode = params.role == Some(contracts::agent::SpawnRole::Mode);
        let lean = if mode {
            None
        } else {
            self.lean_of(&mut params, by_agent)?
        };
        let role = order::check_role(
            params.role,
            by_agent,
            by_agent && !mode && params.prompt.is_some() && params.launch.order.is_none(),
        )?;
        if mode {
            self.mode_of(ctx, &params)?;
        }
        let home = self.dirs_home(ctx, &params.cwd).await;
        dirs::check(&params.launch.extra_dirs, params.engine.as_deref(), &home)?;
        let engine = params.engine.take();
        let machine = if params.machine.is_none() {
            self.shared
                .on_state(here!(), |state| state.rail().get_machine())
                .await?
        } else {
            None
        };
        let pair = self
            .choose_child(&mut params.launch, lean.as_ref(), engine)
            .await?;
        let (mode_prompt, (order, spawn_prompt)) = if mode {
            (params.prompt.take(), (None, None))
        } else {
            (
                None,
                order::order_of(params.prompt, params.launch.order, by_agent)?,
            )
        };
        if let Some(order) = &order {
            order::check_fits(order, spawn_prompt.as_deref(), params.pin.as_ref(), role)?;
        }
        let given = params
            .name
            .as_deref()
            .map(name::given)
            .transpose()
            .map_err(|reason| RpcError::new(code::INVALID_PARAMS, reason))?;
        Ok(SpawnRequest {
            by_user_named: given.is_some()
                && ctx.actor.kind == ActorKind::User
                && params.app_named != Some(true),
            settle_name: given.is_some() && !(params.app_named == Some(true) && !by_agent),
            given,
            parent: params.launch.parent,
            visibility: params.launch.visibility.unwrap_or_default(),
            role,
            order,
            spawn_prompt,
            spawner: by_agent.then(|| ctx.actor.id.clone()),
            pair,
            lean,
            start_settings: params.launch.settings,
            extra_dirs: params.launch.extra_dirs,
            start_attribution: params.start_attribution,
            size,
            cwd: params.cwd,
            branch: params.worktree.clone().map(|w| w.branch),
            base: params.worktree.and_then(|w| w.base),
            machine: params.machine.or(machine),
            permission: params.permission_mode.into(),
            before: None,
            mode_prompt,
            pin: params.pin,
        })
    }

    fn mode_of(&self, ctx: &Ctx, params: &SpawnParams) -> Result<(), RpcError> {
        let refuse = |reason: &str| Err(RpcError::new(code::INVALID_PARAMS, reason.to_owned()));
        let caller = self.shared.node(&ctx.actor.id)?;
        if caller.kind() != NodeKind::Agent || caller.parent.is_some() {
            return Err(RpcError::conflict(
                "a Mode starts only under a root Agent outside any Workstream",
            ));
        }
        if params.launch.order.is_some() {
            return refuse("a Mode takes a first prompt, not an order");
        }
        if params.scout.is_some() || params.extras.is_some() {
            return refuse("a Mode launches with the user's whole setup: no scout or extras");
        }
        if params
            .name
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
        {
            return refuse("a Mode needs a name");
        }
        match params.prompt.as_deref() {
            Some(prompt) if !prompt.trim().is_empty() => {
                if prompt.chars().count() > contracts::agent::MODE_PROMPT_MAX {
                    return refuse("the Mode prompt is too long");
                }
            }
            _ => return refuse("a Mode needs a first prompt"),
        }
        Ok(())
    }

    async fn check_spawner(
        &self,
        ctx: &Ctx,
        params: &mut SpawnParams,
    ) -> Result<(u16, u16), RpcError> {
        if params.start_attribution.is_some() && ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not supply start attribution",
            ));
        }
        if params.launch.visibility == Some(contracts::agent::RailVisibility::Internal)
            && ctx.actor.kind == ActorKind::Agent
        {
            let actor = ctx.actor.id.clone();
            let workstream = self
                .shared
                .on_state(here!(), move |state| -> Result<bool, RpcError> {
                    let node = state.rail().node(crate::rail::agent_id(&actor)?)?;
                    Ok(node.kind() == NodeKind::Workstream)
                })
                .await?;
            if !workstream {
                return Err(RpcError::forbidden(
                    "only a Door may start internal children",
                ));
            }
        }
        let size = self.terminal_size(params.cols, params.rows)?;
        params.engine = models::named(params.engine.take());
        models::check_engine(params.engine.as_deref())?;
        self.check_on(params.engine.as_deref())?;
        models::check_permissions(&ctx.actor, params.permission_mode)?;
        if let Some(settings) = &params.launch.settings {
            if ctx.actor.kind == ActorKind::Agent {
                return Err(RpcError::forbidden(
                    "only the user or the Project's program starts an Agent with settings",
                ));
            }
            claude_code::start_settings::check(settings)?;
        }
        if ctx.actor.kind == ActorKind::Agent {
            let actor = ctx.actor.id.clone();
            let agent = self
                .shared
                .on_state(here!(), move |state| -> Result<bool, RpcError> {
                    Ok(state.rail().node(crate::rail::agent_id(&actor)?).is_ok())
                })
                .await?;
            if !agent {
                return Err(RpcError::forbidden(format!(
                    "{} is not an Agent and may not start an Agent",
                    ctx.actor.id
                )));
            }
            params.launch.parent = Some(ctx.actor.id.clone());
        } else if let Some(parent) = params.launch.parent.clone()
            && {
                let wire = parent.clone();
                self.shared
                    .on_state(here!(), move |state| -> Result<bool, RpcError> {
                        let node = state.rail().node(crate::rail::agent_id(&wire)?)?;
                        Ok(node.kind() == NodeKind::Agent)
                    })
                    .await?
            }
        {
            return Err(RpcError::conflict(format!(
                "{parent} is an Agent: only an Agent's own start nests under it"
            )));
        }
        Ok(size)
    }

    async fn read_relative_cwd(&self, ctx: &Ctx, params: &mut SpawnParams) -> Result<(), RpcError> {
        if params.cwd.is_empty() {
            if ctx.actor.kind != ActorKind::Agent {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "cwd is required; use the project folder {}",
                        self.project_dir().display()
                    ),
                ));
            }
            params.cwd = ".".to_owned();
        }
        let given = Path::new(&params.cwd);
        if given.is_absolute() || ctx.actor.kind != ActorKind::Agent {
            return Ok(());
        }
        let node = self.shared.node(&ctx.actor.id)?;
        let actor = ctx.actor.id.clone();
        let base = match node.worktree() {
            Some(worktree) => Some(worktree.path),
            None => {
                self.shared
                    .on_state(here!(), move |state| match state.runs().slot(&actor) {
                        Some(Slot::Running(run)) => Some(run.cwd().to_owned()),
                        _ => None,
                    })
                    .await
            }
        }
        .ok_or_else(|| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "cwd {} is relative and {} has no folder to read it against; pass an absolute cwd",
                    params.cwd, ctx.actor.id
                ),
            )
        })?;
        let joined = Path::new(&base).join(given);
        let project = self.project_dir();
        let real = joined.canonicalize().unwrap_or_else(|_| joined.clone());
        let real_project = project
            .canonicalize()
            .unwrap_or_else(|_| project.to_owned());
        let inside = real.starts_with(&real_project)
            || self
                .worktree_roots()?
                .iter()
                .any(|root| root.canonicalize().is_ok_and(|root| real.starts_with(root)));
        if !inside {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "cwd {} read against {} is {}, outside the project folder {}",
                    params.cwd,
                    base,
                    real.display(),
                    real_project.display()
                ),
            ));
        }
        params.cwd = real.to_string_lossy().into_owned();
        Ok(())
    }
}
