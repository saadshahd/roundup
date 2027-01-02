use super::*;
use crate::core::here;

#[async_trait]
impl Module for Agents {
    fn namespaces(&self) -> &'static [&'static str] {
        &[
            "agent",
            "rail",
            "project",
            "import",
            "models",
            "workstream",
            "engines",
        ]
    }

    fn revision(&self) -> Option<u64> {
        self.shared.revision()
    }

    async fn call_reply(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Reply, RpcError> {
        if self.misconfigured {
            return Err(RpcError::internal(
                "the Agents were configured after sharing",
            ));
        }
        match method {
            // R3696c: the Rail is the largest reply a keystroke-paced client asks for.
            "rail.tree" => rpc::json(&self.shared.tree()?),
            _ => self.call(ctx, method, value).await.map(Reply::Value),
        }
    }

    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        if self.misconfigured {
            return Err(RpcError::internal(
                "the Agents were configured after sharing",
            ));
        }
        if method == "agent.spawn" {
            crate::order::check_kind(&value, ctx.actor.kind == ActorKind::Agent)?;
        }
        if method == "rail.startDoor" {
            let start = rpc::params(value)?;
            let door = self.start_door_node(ctx, start).await?;
            self.shared.settle();
            return serde_json::to_value(door).map_err(|err| RpcError::internal(err.to_string()));
        }
        let recorded = self.shared.rail_view.durable.recorded();
        let reply =
            contracts::agents_methods!(rpc::dispatch_methods, Agents, self, ctx, method, value);
        self.shared.settle();
        if self.shared.rail_view.durable.recorded() != recorded {
            let kept = self.shared.keep_record().await;
            return reply.and_then(|reply| kept.map(|()| reply));
        }
        reply
    }
}

impl Agents {
    async fn known_node(&self, id: &str) -> Result<(), RpcError> {
        let id = id.to_owned();
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                state.rail().node(crate::rail::agent_id(&id)?)?;
                Ok(())
            })
            .await
    }

    async fn rail_set_alert_level(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SetAlertLevelParams,
    ) -> Result<(), RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not set alert levels"));
        }
        let choice: contracts::agent::SetAlertLevelParams = p;
        if Path::new(&choice.project) != self.project_dir() {
            return Err(RpcError::forbidden(
                "alert level target belongs to another Project",
            ));
        }
        self.shared
            .on_state(here!(), move |state| {
                state
                    .rail()
                    .set_alert_level(crate::rail::agent_id(&choice.id)?, choice.level)
                    .map_err(RpcError::from)
            })
            .await?;
        ctx.emit(EventData::RailChanged);
        Ok(())
    }

    async fn agent_extras(&self, _ctx: &Ctx) -> Result<contracts::agent::Extras, RpcError> {
        Ok(claude_code::extras::available(
            &self.launcher.extras_sources(self.project_dir()),
        ))
    }

    async fn agent_extras_add(
        &self,
        ctx: &Ctx,
        p: contracts::agent::ExtrasAddParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        {
            let params: ExtrasAddParams = p;
            let id = params.id.clone();
            let node = self.add_extras(ctx, params).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(node)
        }
    }

    async fn agent_make_workstream(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        let NodeId { id } = p;
        self.make_workstream(ctx, &id).await
    }

    async fn agent_prompt(
        &self,
        ctx: &Ctx,
        p: contracts::agent::PromptParams,
    ) -> Result<contracts::agent::PromptReply, RpcError> {
        {
            let PromptParams { id, text } = p;
            self.may_steer(&ctx.actor, &id, "Steer").await?;
            let steer = if ctx.actor.kind == ActorKind::User && text.starts_with('/') {
                Steer::User(&text)
            } else {
                Steer::Instruction(&text)
            };
            // AP3, AP6: an Agent's Steer is typed as the user's is; a finished target resumes
            // first, and a target waiting on the user takes no byte.
            // ISE8870a: a user's Steer resumes an asleep Job, as an Agent's does.
            let asleep = self.shared.sleeps_or_wakes(&id).await;
            let (ended, unslotted) = {
                let id = id.clone();
                self.shared
                    .on_state(here!(), move |state| {
                        let runs = state.runs();
                        let run = match runs.slot(&id) {
                            Some(Slot::Running(run)) => Some(run),
                            _ => None,
                        };
                        (run.is_some_and(|run| run.ended()), runs.slot(&id).is_none())
                    })
                    .await
            };
            if ctx.actor.kind == ActorKind::Agent || asleep {
                if ctx.actor.kind == ActorKind::Agent {
                    let waiting = id.clone();
                    self.shared
                        .on_state(here!(), move |state| state.guard_not_waiting(&waiting))
                        .await?;
                }
                if asleep || (ctx.actor.kind == ActorKind::Agent && ended) || unslotted {
                    self.resume(ctx, &id, None, None).await?;
                }
            }
            if ctx.actor.kind == ActorKind::User {
                self.shared.drop_slept_line(&id).await;
            }
            match self.prompt(&id, steer).await {
                Err(PromptError::NotFound { .. }) if self.shared.sleeps_or_wakes(&id).await => {
                    self.resume(ctx, &id, None, None).await?;
                    self.prompt(&id, steer).await?;
                }
                sent => sent?,
            }
            ctx.touch_done(&format!("rail:{id}"));
            Ok(contracts::agent::PromptReply::default())
        }
    }

    async fn agent_interrupt(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            self.may_steer(&ctx.actor, &id, "Interrupt").await?;
            shared
                .interrupt(&id, ctx.actor.kind != ActorKind::User)
                .await?;
            Self::touch_rail(ctx, &id)?;
            Ok(())
        }
    }

    async fn agent_stop(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::StopReply, RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            if let Some(ended) = shared.already_ended(&ctx.actor, &id).await? {
                return Ok(ended);
            }
            let ci = {
                let id = id.clone();
                shared
                    .on_state(here!(), move |state| {
                        Ok::<_, RpcError>(state.rail().ci_link(crate::rail::agent_id(&id)?)?)
                    })
                    .await?
            };
            if let Some(link) = ci {
                self.stop_ci(ctx, &id, &link).await?;
                return Ok(contracts::agent::StopReply::default());
            }
            shared.guard_reach_on_core(&ctx.actor, &id, false).await?;
            shared.stop(ctx.actor.clone(), &id).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(contracts::agent::StopReply::default())
        }
    }

    async fn agent_continue_here(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        let NodeId { id } = p;
        let node = self.continue_ci(ctx, &id).await?;
        Self::touch_rail(ctx, &id)?;
        Ok(node)
    }

    async fn agent_worktree_state(
        &self,
        ctx: &Ctx,
        p: contracts::agent::WorktreeStateParams,
    ) -> Result<contracts::agent::WorktreeState, RpcError> {
        let shared = &self.shared;
        {
            let contracts::agent::WorktreeStateParams { id, fresh } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, true).await?;
            let state = self.worktree_state(&id, fresh).await?;
            self.raise_failed_builder(ctx, &id, &state).await;
            Ok(state)
        }
    }

    async fn agent_changed_files(
        &self,
        ctx: &Ctx,
        p: contracts::agent::ChangedFilesParams,
    ) -> Result<contracts::agent::ChangedFiles, RpcError> {
        let contracts::agent::ChangedFilesParams { id, to, group } = p;
        if group.is_some() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "group_target: the file list is read through agent.ownedChanges",
            ));
        }
        self.shared
            .guard_reach_on_core(&ctx.actor, &id, true)
            .await?;
        self.changed_files(&id, to).await
    }

    async fn agent_call_paths(
        &self,
        _ctx: &Ctx,
        p: contracts::agent::CallPathsParams,
    ) -> Result<contracts::agent::CallPaths, RpcError> {
        self.known_node(&p.id).await?;
        self.call_paths(&p.id, p.group, p.to, p.language).await
    }

    async fn agent_printed_commands(
        &self,
        _ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::PrintedCommands, RpcError> {
        self.printed_commands_read(&p.id)
            .await
            .map(|(commands, read_at)| contracts::agent::PrintedCommands { commands, read_at })
    }

    async fn agent_run_printed(
        &self,
        ctx: &Ctx,
        p: contracts::agent::RunPrintedParams,
    ) -> Result<contracts::terminal::Opened, RpcError> {
        self.run_printed(ctx, p).await
    }

    async fn agent_repeat_scan(
        &self,
        _ctx: &Ctx,
        p: contracts::agent::ChangedFilesParams,
    ) -> Result<contracts::agent::ScanSpots, RpcError> {
        self.known_node(&p.id).await?;
        self.repeat_scan(&p.id, p.group).await
    }

    async fn agent_post_spots(
        &self,
        ctx: &Ctx,
        p: contracts::agent::PostSpotsParams,
    ) -> Result<(), RpcError> {
        self.shared
            .guard_reach_on_core(&ctx.actor, &p.id, true)
            .await?;
        if ctx.actor.kind == contracts::ActorKind::Agent && ctx.actor.id != p.id {
            return Err(RpcError::forbidden("an Agent posts only its own spots"));
        }
        self.post_spots(p).await
    }

    async fn agent_spots(
        &self,
        _ctx: &Ctx,
        p: contracts::agent::SpotsParams,
    ) -> Result<contracts::agent::Spots, RpcError> {
        self.known_node(&p.id).await?;
        self.spots(&p.id, p.group).await
    }

    async fn agent_owned_changes(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        let NodeId { id } = p;
        self.shared
            .guard_reach_on_core(&ctx.actor, &id, true)
            .await?;
        self.owned_changes(&id).await
    }

    async fn agent_compare_file(
        &self,
        ctx: &Ctx,
        p: contracts::agent::CompareFileParams,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        let shared = &self.shared;
        {
            let contracts::agent::CompareFileParams {
                id,
                path,
                to,
                group,
                from,
                record,
            } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, true).await?;
            self.compare_file(&id, &path, to, group, from, record).await
        }
    }

    async fn agent_remote_main(
        &self,
        _ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::RemoteMain, RpcError> {
        self.known_node(&p.id).await?;
        self.remote_main(&p.id).await
    }

    async fn agent_fetch_remote_main(
        &self,
        _ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::FetchedMain, RpcError> {
        self.known_node(&p.id).await?;
        self.fetch_remote_main(&p.id).await
    }

    async fn agent_land(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::Landed, RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, false).await?;
            let landed = self.land(&id).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(landed)
        }
    }

    async fn agent_adoptable(
        &self,
        ctx: &Ctx,
        _p: (),
    ) -> Result<Vec<contracts::agent::Adoptable>, RpcError> {
        self.adoptable(ctx).await
    }

    async fn agent_offshoot(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.offshoot(ctx, &p.id).await
    }

    async fn agent_adopt(
        &self,
        ctx: &Ctx,
        p: contracts::agent::AdoptParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.adopt(ctx, p).await
    }

    async fn agent_discard(&self, ctx: &Ctx, p: contracts::agent::NodeId) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, false).await?;
            shared.discard(ctx.actor.clone(), &id).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(())
        }
    }

    async fn agent_resume(
        &self,
        ctx: &Ctx,
        p: contracts::agent::ResumeParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        let shared = &self.shared;
        {
            let contracts::agent::ResumeParams {
                id,
                mode,
                permission_mode,
            } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, false).await?;
            let before = {
                let id = id.clone();
                shared
                    .on_state(here!(), move |state| match state.runs().slot(&id) {
                        Some(Slot::Running(run)) => Some(run.attempt().to_owned()),
                        _ => None,
                    })
                    .await
            };
            let node = self
                .resume_or_start_fresh(ctx, &id, mode, permission_mode)
                .await?;
            {
                let id = id.clone();
                shared
                    .on_state(here!(), move |state| {
                        if let Some(Slot::Running(run)) = state.runs().slot_mut(&id)
                            && before.as_deref() != Some(run.attempt())
                        {
                            run.note_resumed_cold();
                        }
                    })
                    .await;
            }
            Self::touch_rail(ctx, &id)?;
            Ok(node)
        }
    }

    async fn agent_set_visibility(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SetVisibilityParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        let p: contracts::agent::SetVisibilityParams = p;
        let (actor, id, visibility) = (ctx.actor.clone(), p.id.clone(), p.visibility);
        let changed = self
            .shared
            .on_state(here!(), move |state| -> Result<bool, RpcError> {
                let rail = state.rail();
                let node = rail.node(crate::rail::agent_id(&id)?)?;
                if node.kind() != NodeKind::Agent
                    || (actor.kind == ActorKind::Agent
                        && (node.parent.as_deref() != Some(&actor.id)
                            || rail.node(crate::rail::agent_id(&actor.id)?)?.kind()
                                != NodeKind::Workstream))
                {
                    return Err(RpcError::forbidden(
                        "only a Door may choose visibility for its direct Agent children",
                    ));
                }
                let runs = crate::rail_view::published::RunSnapshot::only(&id, &state.runs());
                let presented = state.shared().present(
                    node,
                    &runs,
                    &rail,
                    &rail.feedback_counts()?,
                    crate::rail_view::finished_of(&rail, &id)?,
                )?;
                if visibility == contracts::agent::RailVisibility::Internal
                    && let Some(reason) = super::rail_view::visibility_reason(&presented)
                {
                    return Err(RpcError::new(code::INVALID_PARAMS, reason));
                }
                Ok(rail.set_visibility(crate::rail::agent_id(&id)?, visibility)?)
            })
            .await?;
        if changed {
            ctx.touch(contracts::Verb::Wrote, &format!("agent:{}", p.id))?;
            ctx.emit(EventData::RailChanged);
        }
        self.shared.node_on_core(&p.id).await
    }

    async fn agent_channel_up(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            shared.channel_up(&ctx.actor, &id).await?;
            Ok(())
        }
    }

    async fn agent_permission_advice(
        &self,
        ctx: &Ctx,
        p: contracts::agent::PermissionParams,
    ) -> Result<contracts::agent::PermissionVerdict, RpcError> {
        if ctx.actor.kind != contracts::ActorKind::Agent || ctx.actor.id != p.id {
            return Err(RpcError::forbidden(format!(
                "{} may not answer the permission prompts of {}",
                ctx.actor.id, p.id
            )));
        }
        let allow = self.shared.permission_allowed(&p.id, &p.payload).await;
        Ok(contracts::agent::PermissionVerdict { allow })
    }

    async fn agent_signal(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SignalParams,
    ) -> Result<Option<contracts::agent::SignalOutcome>, RpcError> {
        let shared = &self.shared;
        {
            let SignalParams {
                id,
                attempt,
                payload,
                report: _,
            } = p;
            shared.follow_transcript(&id, &payload).await;
            if let Some(prompt) = crate::hooks::see(&payload).prompt
                && let Some(observer) = shared.events.inbox.prompted.get()
            {
                observer(&id, prompt).await;
            }
            let stop = payload.get("hook_event_name").and_then(|e| e.as_str()) == Some("Stop");
            let agent_event = crate::codex::agent_event(&payload);
            let closing = crate::agy::closing_message(&payload).map(str::to_owned);
            shared
                .observe_in_lane(
                    ctx.actor.clone(),
                    &id,
                    &attempt,
                    Observation::Signal(payload),
                )
                .await?;
            if stop || agent_event {
                shared.wake_table_read(&id);
            }
            if let Some(message) = closing {
                shared.ask_for_waiting_pad(&id, &attempt, &message);
            }
            Ok(None::<SignalOutcome>)
        }
    }

    async fn rail_tree(&self, _ctx: &Ctx) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        self.tree()
    }

    async fn workstream_set_auto(
        &self,
        ctx: &Ctx,
        p: contracts::workstream::AutoParams,
    ) -> Result<(), RpcError> {
        {
            let choice = p;
            self.set_auto(ctx, choice).await?;
            Ok(())
        }
    }

    async fn agent_create_mode(
        &self,
        ctx: &Ctx,
        p: contracts::agent::CreateModeParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.create_mode(ctx, p).await
    }

    async fn agent_set_mode_prompt(
        &self,
        ctx: &Ctx,
        p: contracts::agent::ModePromptParams,
    ) -> Result<(), RpcError> {
        self.set_mode_prompt(ctx, p).await?;
        Ok(())
    }

    async fn agent_instructions(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::Instructions, RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            if ctx.actor.kind != ActorKind::User {
                shared.guard_reach_on_core(&ctx.actor, &id, true).await?;
            }
            shared
                .on_state(here!(), move |state| {
                    Ok(state.rail().instructions(
                        crate::rail::agent_id(&id)?,
                        &state.shared().project_dir.to_string_lossy(),
                    )?)
                })
                .await
        }
    }

    async fn agent_servers(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::servers::ServerList, RpcError> {
        let shared = &self.shared;
        shared.guard_reach_on_core(&ctx.actor, &p.id, true).await?;
        Ok(shared.events.servers.get(&p.id))
    }

    async fn agent_commands(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::SessionCommands, RpcError> {
        let shared = &self.shared;
        shared.guard_reach_on_core(&ctx.actor, &p.id, true).await?;
        let read = || {
            let id = p.id.clone();
            shared.on_state(here!(), move |state| match state.runs().slot(&id) {
                Some(Slot::Running(run)) => {
                    let view = run.view();
                    Some((
                        run.attempt().to_owned(),
                        view.commands.to_vec(),
                        view.commands_asked,
                    ))
                }
                _ => None,
            })
        };
        let Some((attempt, mut commands, asked)) = read().await else {
            let kept = shared
                .ci_commands
                .lock()
                .unwrap_or_else(|poisoned| poisoned.into_inner())
                .get(&p.id)
                .cloned();
            return Ok(contracts::agent::SessionCommands {
                commands: kept.unwrap_or_default(),
            });
        };
        if commands.is_empty() && !asked {
            let id = crate::rail::agent_id(&p.id)?;
            let saved = shared
                .on_state(here!(), move |state| state.rail().conversation(id))
                .await;
            if let Ok(Some((_, cwd))) = saved {
                self.ask_commands(&p.id, &attempt, std::path::Path::new(&cwd))
                    .await;
                commands = read().await.map(|(_, list, _)| list).unwrap_or_default();
            }
        }
        Ok(contracts::agent::SessionCommands { commands })
    }

    async fn agent_spawn_prompt(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::SpawnPrompt, RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, true).await?;
            shared
                .on_state(here!(), move |state| {
                    let rail = state.rail();
                    Ok(contracts::agent::SpawnPrompt {
                        prompt: rail.spawn_prompt(crate::rail::agent_id(&id)?)?,
                        role: rail.role(crate::rail::agent_id(&id)?)?,
                    })
                })
                .await
        }
    }

    async fn rail_create_workstream(
        &self,
        ctx: &Ctx,
        p: contracts::agent::CreateWorkstreamParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.create_workstream(ctx, p).await
    }

    async fn rail_group(
        &self,
        ctx: &Ctx,
        p: contracts::agent::GroupParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not group Rail selections",
            ));
        }
        let selection: contracts::agent::GroupParams = p;
        let ids = selection.ids.clone();
        let node = self
            .shared
            .on_state(here!(), move |state| {
                state.rail().group(&ids).map_err(RpcError::from)
            })
            .await?;
        Self::touch_rail(ctx, &node.id)?;
        for id in selection
            .ids
            .iter()
            .collect::<std::collections::HashSet<_>>()
        {
            Self::touch_rail(ctx, id)?;
        }
        ctx.emit(EventData::RailChanged);
        Ok(node)
    }

    async fn rail_rename(
        &self,
        ctx: &Ctx,
        p: contracts::agent::RenameParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        let shared = &self.shared;
        {
            let RenameParams { id, name } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, true).await?;
            if let Some(too_long) = name::too_long(&name) {
                return Err(RpcError::new(code::INVALID_PARAMS, too_long));
            }
            let (actor, key) = (ctx.actor.clone(), id.clone());
            let node = shared
                .on_state(here!(), move |state| -> Result<RailNode, RpcError> {
                    let mut rail = state.rail();
                    let user = actor.kind == ActorKind::User;
                    let before = rail.node(crate::rail::agent_id(&key)?)?.base.name;
                    let node = rail.rename(crate::rail::agent_id(&key)?, &name)?;
                    if user {
                        rail.set_user_named(crate::rail::agent_id(&key)?)?;
                    }
                    // Publish before releasing Rail: both producers follow its commit order.
                    if node.name != before {
                        state.shared().bus.emit(
                            actor,
                            EventData::RailRenamed {
                                id: node.id.clone(),
                                name: node.name.clone(),
                            },
                        );
                    }
                    if let Some(slot) = state.runs().slot_mut(&key) {
                        slot.settle_name();
                    }
                    Ok(node)
                })
                .await?;
            Self::touch_rail(ctx, &id)?;
            ctx.emit(EventData::RailChanged);
            shared.node_on_core(&node.id).await
        }
    }

    async fn terminal_open(
        &self,
        _ctx: &Ctx,
        p: contracts::terminal::OpenParams,
    ) -> Result<contracts::terminal::Opened, RpcError> {
        self.open_terminal(p).await
    }

    async fn engines_status(
        &self,
        _ctx: &Ctx,
    ) -> Result<contracts::engines::EnginesStatus, RpcError> {
        self.engines_view().await
    }

    async fn rail_tokens(
        &self,
        _ctx: &Ctx,
        p: contracts::tokens::TokensParams,
    ) -> Result<contracts::tokens::WorkstreamTokens, RpcError> {
        self.tokens_view(p).await
    }

    async fn models_list(&self, _ctx: &Ctx) -> Result<contracts::project::ModelList, RpcError> {
        // The Adapter's static table: no Project item is read, so no Touch is written to `project.db`.
        Ok(models::list())
    }

    async fn project_get(
        &self,
        _ctx: &Ctx,
    ) -> Result<contracts::project::ProjectSettings, RpcError> {
        let shared = &self.shared;
        {
            let (worktrees, models, mcp, machine) = shared
                .on_state(here!(), |state| -> Result<_, RpcError> {
                    let roles: Vec<&str> = Role::ALL.iter().map(|role| role.id()).collect();
                    let rail = state.rail();
                    Ok((
                        rail.get_worktrees()?,
                        rail.get_models(&roles)?,
                        rail.get_mcp()?,
                        rail.get_machine()?,
                    ))
                })
                .await?;
            Ok(ProjectSettings {
                machine,
                worktrees,
                models,
                mcp,
            })
        }
    }

    async fn project_map(&self, _ctx: &Ctx) -> Result<contracts::project::ProjectMap, RpcError> {
        let project = self.shared.project_dir.clone();
        let git = self.shared.git.clone();
        // Reads files and runs git: off the async threads, and fresh on each call (P17).
        let tracked = crate::lane::unlaned()
            .joined(move || git.tracked_lines(&project))
            .await
            .map_err(|err| RpcError::internal(err.to_string()))?
            .map_err(RpcError::conflict)?;
        let project = self.shared.project_dir.clone();
        crate::lane::unlaned()
            .joined(move || crate::project_map::build(&project, tracked))
            .await
            .map_err(|err| RpcError::internal(err.to_string()))
    }

    async fn project_rename(
        &self,
        ctx: &Ctx,
        p: contracts::project::RenameParams,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let contracts::project::RenameParams { name } = p;
            let name = name.trim();
            if name.is_empty() || name.chars().count() > 40 || name.contains(['\n', '\r']) {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "a Project's name is 1 to 40 characters on one line",
                ));
            }
            let path = shared.project_dir.to_string_lossy().into_owned();
            ctx.touch(contracts::Verb::Wrote, &format!("project:{path}"))?;
            ctx.emit(EventData::ProjectRequested(
                contracts::project::Requested::Rename {
                    path,
                    name: name.to_owned(),
                },
            ));
            Ok(())
        }
    }

    async fn rail_move(&self, ctx: &Ctx, p: contracts::agent::MoveParams) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let MoveParams { id, parent, index } = p;
            shared.guard_reach_on_core(&ctx.actor, &id, false).await?;
            let moved = id.clone();
            shared
                .on_state(here!(), move |state| {
                    state.rail().move_node(
                        crate::rail::agent_id(&moved)?,
                        parent.as_deref().map(crate::rail::agent_id).transpose()?,
                        index,
                    )?;
                    Ok::<_, RpcError>(())
                })
                .await?;
            Self::touch_rail(ctx, &id)?;
            ctx.emit(EventData::RailChanged);
            Ok(())
        }
    }

    async fn rail_remove_selection(
        &self,
        _ctx: &Ctx,
        _p: contracts::agent::RemoveSelectionParams,
    ) -> Result<contracts::agent::Removal, RpcError> {
        Err(RpcError::forbidden(
            "selection removal requires the Project Daemon",
        ))
    }
}
