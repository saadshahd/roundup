use super::*;
use crate::core::here;
use contracts::agent::{CreateModeParams, ModePromptParams, Order, ResumeMode, SaveAsModeParams};

impl Agents {
    pub(super) async fn make_workstream(&self, ctx: &Ctx, id: &str) -> Result<RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not convert an Agent"));
        }
        let _lifecycle = self.shared.door_lifecycle.read().await;
        let wire = id.to_owned();
        let live = self
            .shared
            .on_state(here!(), move |state| -> Result<bool, RpcError> {
                let id = wire.as_str();
                let mut rail = state.rail();
                let node = rail.node(crate::rail::agent_id(id)?)?;
                if node.kind() != NodeKind::Agent
                    || node.parent.is_some()
                    || node.mode_prompt().is_some()
                    || !rail.has_conversation(crate::rail::agent_id(id)?)?
                    || !rail.convert_kind(crate::rail::agent_id(id)?, true)?
                {
                    return Err(RpcError::conflict(format!(
                        "{id} is not a root Agent with a saved conversation"
                    )));
                }
                let (git, project) = (&state.shared().git, &state.shared().project_dir);
                if let Err(error) =
                    crate::changes_fill::fill_agent(&rail, git, project, crate::rail::agent_id(id)?)
                {
                    log::warn!("agents: could not fill {id}'s earlier changes: {error}");
                }
                crate::changes_fill::count_changes(&rail, git);
                Ok(matches!(state.runs().slot(id), Some(Slot::Running(run)) if !run.ended()))
            })
            .await?;
        if live
            && let Err(error) = self
                .resume_conversation(
                    ctx,
                    id,
                    Resumption {
                        ack_bound: RESUME_ACK_BOUND,
                        conversation: None,
                        fork: false,
                        prompt: None,
                        publication: RailPublication::Immediate,
                        mode: Some(ResumeMode::Normal),
                        permission_mode: self.launcher.selected_permission_mode(id),
                        size: self.default_terminal_size(),
                    },
                )
                .await
        {
            let wire = id.to_owned();
            self.shared
                .on_state(here!(), move |state| -> Result<_, RpcError> {
                    state
                        .rail()
                        .convert_kind(crate::rail::agent_id(&wire)?, false)?;
                    Ok(())
                })
                .await?;
            return Err(error);
        }
        ctx.emit(EventData::RailChanged);
        self.shared.node_on_core(id).await
    }

    pub(super) async fn save_as_mode(
        &self,
        ctx: &Ctx,
        SaveAsModeParams { id, name }: SaveAsModeParams,
    ) -> Result<RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not save a Mode"));
        }
        let name = name.trim();
        if name.is_empty() {
            return Err(RpcError::new(code::INVALID_PARAMS, "a Mode needs a name"));
        }
        let Some(lean) = Launcher::load_lean(&self.dir, &id)? else {
            return Err(RpcError::conflict(format!(
                "{id} keeps the user's full setup: it was not started by an Agent"
            )));
        };
        let (wire, name) = (id.clone(), name.to_owned());
        let mode = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let id = wire;
                let mut rail = state.rail();
                let agent = rail.node(crate::rail::agent_id(&id)?)?;
                if agent.kind() != NodeKind::Agent || agent.mode_prompt().is_some() {
                    return Err(RpcError::conflict(format!("{id} is not an ordinary Agent")));
                }
                let prompt = match &agent.work() {
                    Some(Order::Work { ask, .. }) if !ask.trim().is_empty() => ask.clone(),
                    _ => agent.name.clone(),
                };
                let mode = rail.insert_agent(crate::rail::NewAgent {
                    name: &name,
                    engine: agent.engine().as_deref(),
                    model: agent.model().as_deref(),
                    effort: agent.effort().as_deref(),
                    mode_prompt: Some(&prompt),
                    ..Default::default()
                })?;
                rail.set_user_named(crate::rail::agent_id(&mode.id)?)?;
                Ok(mode)
            })
            .await?;
        Launcher::save_lean(&self.dir, &mode.id, &lean)?;
        ctx.emit(EventData::RailChanged);
        self.shared.node_on_core(&mode.id).await
    }

    pub(super) async fn create_mode(
        &self,
        ctx: &Ctx,
        CreateModeParams {
            start_attribution,
            name,
            prompt,
        }: CreateModeParams,
    ) -> Result<RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not create a Mode"));
        }
        let name = name.trim().to_owned();
        if let Some(too_long) = crate::name::too_long(&name) {
            return Err(RpcError::new(code::INVALID_PARAMS, too_long));
        }
        if name.is_empty() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "a Mode needs a valid name",
            ));
        }
        if prompt.trim().is_empty() {
            return Err(RpcError::new(code::INVALID_PARAMS, "a Mode needs a prompt"));
        }
        if prompt.chars().count() > contracts::agent::MODE_PROMPT_MAX {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "the Mode prompt is too long",
            ));
        }
        let attribution = start_attribution.clone();
        let mode = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let mut rail = state.rail();
                let mode = rail.insert_agent(crate::rail::NewAgent {
                    name: &name,
                    start_attribution: attribution.as_ref(),
                    mode_prompt: Some(&prompt),
                    ..Default::default()
                })?;
                rail.set_user_named(crate::rail::agent_id(&mode.id)?)?;
                Ok(mode)
            })
            .await?;
        Self::touch_creation(ctx, &mode.id, start_attribution.as_ref())?;
        ctx.emit(EventData::RailChanged);
        self.shared.node_on_core(&mode.id).await
    }

    pub(super) async fn set_mode_prompt(
        &self,
        ctx: &Ctx,
        ModePromptParams { id, prompt }: ModePromptParams,
    ) -> Result<(), RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not set a Mode prompt",
            ));
        }
        let prompt = prompt.filter(|text| !text.trim().is_empty());
        if prompt
            .as_deref()
            .is_some_and(|text| text.chars().count() > contracts::agent::MODE_PROMPT_MAX)
        {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "the Mode prompt is too long",
            ));
        }
        let wire = id.clone();
        let changed = self
            .shared
            .on_state(here!(), move |state| -> Result<bool, RpcError> {
                let mut rail = state.rail();
                let node = rail.node(crate::rail::agent_id(&wire)?)?;
                if node.kind() != NodeKind::Agent
                    || (node.parent.is_some() && (prompt.is_some() || node.mode_prompt().is_none()))
                {
                    return Err(RpcError::not_found("root Agent"));
                }
                Ok(rail.set_mode_prompt(crate::rail::agent_id(&wire)?, prompt.as_deref())?)
            })
            .await?;
        if changed {
            ctx.touch(contracts::Verb::Wrote, &format!("agent:{id}"))?;
            ctx.emit(EventData::RailChanged);
        }
        Ok(())
    }
}
