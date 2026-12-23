use super::*;

impl Agents {
    /// A36, M12, U3802: check a call's Engine, Model and Effort and settle the choice `role`
    /// starts on: the call's own, else the Project's.
    pub(super) fn choose(
        &self,
        role: Role,
        engine: Option<String>,
        model: Option<String>,
        effort: Option<String>,
    ) -> Result<models::Resolved, RpcError> {
        let startable = self.startable()?;
        let engine = match engine {
            None => Some(
                if models::list()
                    .engines
                    .iter()
                    .any(|offer| offer.id != models::AUTO && startable(&offer.id))
                {
                    models::AUTO.to_owned()
                } else {
                    models::current()
                },
            ),
            named => named,
        };
        self.check_on(engine.as_deref())?;
        if engine.as_deref() == Some(models::AUTO) {
            let class = match role {
                Role::Door => auto_route::WorkClass::Door,
                Role::Agent => auto_route::WorkClass::Fix,
                Role::Scout => auto_route::WorkClass::Scout,
            };
            return self.choose_auto(class, false, model, effort, |id| startable(id));
        }
        models::check_listed(engine.as_deref(), model.as_deref(), effort.as_deref())?;
        Ok(models::resolve(
            &ProjectModels { roles: Vec::new() },
            role,
            engine,
            model,
            effort,
        ))
    }

    fn choose_auto(
        &self,
        class: auto_route::WorkClass,
        builder: bool,
        model: Option<String>,
        effort: Option<String>,
        only: impl Fn(&str) -> bool,
    ) -> Result<models::Resolved, RpcError> {
        let lists =
            |id: &str| models::check_listed(Some(id), model.as_deref(), effort.as_deref()).is_ok();
        let listed = models::list()
            .engines
            .iter()
            .any(|offer| only(&offer.id) && lists(&offer.id));
        if !listed {
            models::check_listed(
                Some(&models::current()),
                model.as_deref(),
                effort.as_deref(),
            )?;
        }
        let history = self.shared.rail().route_history(class.name(), self.now())?;
        let routed = models::route_auto(
            class,
            &self.engine_order()?,
            |id| only(id) && lists(id),
            &history,
            limits::global(),
        )?;
        let on_claude_code = claude_code::engines()
            .iter()
            .any(|(id, _)| *id == routed.engine);
        let (model, effort) = if class == auto_route::WorkClass::Door {
            (model, effort)
        } else if builder
            && on_claude_code
            && !history.exhausted.contains_key(&(
                routed.engine.clone(),
                models::default_for(models::Work::Builder).0.to_owned(),
            ))
        {
            let (default_model, default_effort) = models::default_for(models::Work::Builder);
            (
                model.or_else(|| Some(default_model.to_owned())),
                effort.or_else(|| Some(default_effort.to_owned())),
            )
        } else {
            (model.or(routed.model), effort.or(routed.effort))
        };
        let mut pair = self.choose(Role::Agent, Some(routed.engine), model, effort)?;
        pair.route_reason = routed.route_reason.map(|reason| {
            let why = reason.split_once(": ").map_or("", |(_, why)| why);
            format!(
                "{} {} {}: {why}",
                pair.engine,
                pair.model.as_deref().unwrap_or_default(),
                pair.effort.as_deref().unwrap_or_default()
            )
        });
        Ok(pair)
    }

    /// CC2: `choose` for an `agent.spawn`, then the default pair for a Builder child (`lean`).
    pub(super) fn choose_child(
        &self,
        launch: &mut contracts::agent::LaunchParams,
        lean: Option<&claude_code::Lean>,
        engine: Option<String>,
        parent: Option<String>,
    ) -> Result<models::Resolved, RpcError> {
        let scout = lean.is_some_and(|lean| lean.scout);
        let engine = match engine {
            Some(engine) => Some(engine),
            None if scout => None,
            None => parent.filter(|parent| self.check_on(Some(parent)).is_ok()),
        };
        let startable = self.startable()?;
        let engine = engine.or_else(|| {
            (!models::list()
                .engines
                .iter()
                .any(|offer| offer.id != models::AUTO && startable(&offer.id)))
            .then(models::current)
        });
        if scout
            && let Some(engine) = engine.as_deref()
            && engine != models::AUTO
            && !claude_code::engines().iter().any(|(id, _)| *id == engine)
        {
            let capable = claude_code::engines()
                .iter()
                .map(|(id, _)| *id)
                .collect::<Vec<_>>()
                .join(", ");
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "engine {engine} cannot run a scout; start it on {capable} or start a job without scout"
                ),
            ));
        }
        if engine.is_none() || engine.as_deref() == Some(models::AUTO) {
            let class = match (scout, lean.is_some()) {
                (true, _) => auto_route::WorkClass::Scout,
                (false, true) => auto_route::WorkClass::JobBuild,
                (false, false) => auto_route::WorkClass::Fix,
            };
            self.check_on(engine.as_deref())?;
            let startable = self.startable()?;
            let off = self.engines_off()?;
            let named = engine.is_some();
            let builder = !scout && lean.is_some();
            return self.choose_auto(
                class,
                builder,
                launch.model.take(),
                launch.effort.take(),
                |id| {
                    (!scout || claude_code::engines().iter().any(|(own, _)| *own == id))
                        && !off.iter().any(|own| own == id)
                        && (named || startable(id))
                },
            );
        }
        let pair = self.choose(
            Role::Agent,
            engine,
            launch.model.take(),
            launch.effort.take(),
        )?;
        Ok(models::with_defaults(
            pair,
            Role::Agent,
            lean.is_some(),
            scout,
        ))
    }

    pub(super) fn project_models(&self) -> Result<ProjectModels, RpcError> {
        let roles: Vec<&str> = Role::ALL.iter().map(|role| role.id()).collect();
        Ok(self.shared.rail().get_models(&roles)?)
    }

    /// A37: change the Model and Effort of node `id`. A live Agent is stopped and resumed once on
    /// the new pair; any other only stores it.
    pub(super) async fn set_model(
        &self,
        ctx: &Ctx,
        SetModelParams {
            id,
            model,
            effort,
            confirmed,
        }: SetModelParams,
    ) -> Result<RailNode, RpcError> {
        if ctx.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden(
                "only the user changes an Agent's model: it spends the user's usage",
            ));
        }
        if !confirmed {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "confirmed must be true: the Agent re-reads its conversation on the new model",
            ));
        }
        let id = id.as_str();
        let parked = self.shared.node(id)?;
        let role = match parked.kind() {
            NodeKind::Workstream => Role::Door,
            NodeKind::Agent => Role::Agent,
            NodeKind::Group => return Err(RpcError::conflict("a Group has no model")),
            NodeKind::Extension => return Err(RpcError::conflict("an Extension has no model")),
        };
        // U3802: the Engine the node runs on owns the list its Model and Effort come from. The
        // Engine itself never changes here: a saved conversation is its Engine's.
        models::check_listed(
            parked.engine().as_deref(),
            model.as_deref(),
            effort.as_deref(),
        )?;
        let pair = models::resolve(
            &ProjectModels { roles: Vec::new() },
            role,
            parked.engine(),
            model,
            effort,
        );
        if (&parked.model(), &parked.effort()) == (&pair.model, &pair.effort) {
            return Ok(parked);
        }
        self.restart_on(ctx, &parked, pair).await?;
        ctx.emit(EventData::RailChanged);
        self.shared.node(id)
    }

    /// Store `pair` for `parked` and, when it is live, stop it and resume it once on the pair.
    async fn restart_on(
        &self,
        ctx: &Ctx,
        parked: &RailNode,
        pair: models::Resolved,
    ) -> Result<(), RpcError> {
        let id = parked.id.as_str();
        let live = parked.channel().is_some();
        if live
            && !self
                .shared
                .rail()
                .has_conversation(crate::rail::agent_id(id)?)?
        {
            return Err(RpcError::conflict(format!(
                "{id} has no saved conversation yet to resume on the new model"
            )));
        }
        if live {
            self.shared.stop(ctx.actor.clone(), id).await?;
        }
        self.shared.rail().set_pair(
            crate::rail::agent_id(id)?,
            parked.engine().as_deref(),
            pair.model.as_deref(),
            pair.effort.as_deref(),
            None,
        )?;
        if live {
            let bound = match parked.kind() {
                NodeKind::Workstream => START_DOOR_ACK_BOUND,
                _ => RESUME_ACK_BOUND,
            };
            self.resume_saved(
                ctx,
                id,
                bound,
                self.launcher.selected_permission_mode(id),
                self.default_terminal_size(),
            )
            .await?;
        }
        Ok(())
    }

    /// CC2: a Builder on its default Model whose PR's checks failed moves to Opus on the same
    /// Effort. Its Model is Opus afterwards, so this holds once.
    pub(super) async fn raise_failed_builder(
        &self,
        ctx: &Ctx,
        id: &str,
        state: &contracts::agent::WorktreeState,
    ) {
        use contracts::agent::{WorktreeCheckConclusion, WorktreeCiState};
        let ci_failed = state
            .ci
            .as_ref()
            .is_some_and(|ci| !ci.stale && ci.state == WorktreeCiState::Failed);
        let check_failed = state.evidence.as_ref().is_some_and(|evidence| {
            !evidence.stale
                && evidence
                    .checks
                    .iter()
                    .any(|check| check.conclusion == WorktreeCheckConclusion::Failed)
        });
        if !(ci_failed || check_failed) {
            return;
        }
        let Ok(parked) = self.shared.node(id) else {
            return;
        };
        let (builder, _) = models::default_for(models::Work::Builder);
        if parked.kind() != NodeKind::Agent
            || parked.parent.is_none()
            || parked.channel().is_none()
            || parked.model().as_deref() != Some(builder)
            || parked
                .engine()
                .as_deref()
                .is_some_and(|e| e != models::current())
        {
            return;
        }
        let pair = models::Resolved {
            engine: models::current(),
            model: Some("opus".to_owned()),
            effort: parked.effort(),
            route_reason: None,
        };
        if self.restart_on(ctx, &parked, pair).await.is_ok() {
            ctx.emit(EventData::RailChanged);
        }
    }
}

impl Agents {
    pub fn refresh_limits(&self) {
        limits::global().refresh_all();
    }

    pub fn working(&self) -> bool {
        self.shared
            .runs()
            .values()
            .any(|agent| matches!(&agent.slot, Slot::Running(run) if !run.ended()))
    }

    pub fn note_spent(&self, id: &str, payload: &serde_json::Value) -> Option<i64> {
        let node = self.shared.node(id).ok()?;
        let (engine, model) = (node.engine()?, node.model()?);
        if engine != opencode::engine().0 {
            return None;
        }
        let spent = opencode::spent(payload, self.now())?;
        let listed: Vec<String> = opencode::models().into_iter().map(|(id, _)| id).collect();
        let (until, models) = opencode::marked(&spent, &model, &listed);
        let mut rail = self.shared.rail();
        for model in &models {
            rail.mark_exhausted(&engine, model, until).ok()?;
        }
        Some(until)
    }
}
