use super::*;

#[async_trait]
impl Module for Agents {
    fn namespaces(&self) -> &'static [&'static str] {
        &["agent", "rail", "project", "import", "models", "workstream"]
    }

    fn revision(&self) -> Option<u64> {
        self.shared.revision()
    }

    async fn call_reply(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Reply, RpcError> {
        self.shared.resume_snoozing();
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
        self.shared.resume_snoozing();
        if self.misconfigured {
            return Err(RpcError::internal(
                "the Agents were configured after sharing",
            ));
        }
        contracts::agents_methods!(rpc::dispatch_methods, Agents, self, ctx, method, value)
    }
}

impl Agents {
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
            .rail()
            .set_alert_level(crate::rail::agent_id(&choice.id)?, choice.level)?;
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
    ) -> Result<(), RpcError> {
        {
            let PromptParams { id, text } = p;
            self.may_steer(&ctx.actor, &id, "Steer")?;
            let steer = if ctx.actor.kind == ActorKind::User && text.starts_with('/') {
                Steer::User(&text)
            } else {
                Steer::Instruction(&text)
            };
            // AP3, AP6: an Agent's Steer is typed as the user's is; a finished target resumes
            // first, and a target waiting on the user takes no byte.
            // ISE8870a: a user's Steer resumes a Job that ended for idleness, as an Agent's does.
            let idle_ended = || {
                matches!(
                    self.shared.runs().slot(&id),
                    Some(Slot::Running(run)) if run.ended_by() == Some(contracts::agent::EndedBy::Idle)
                )
            };
            let ended = || {
                matches!(
                    self.shared.runs().slot(&id),
                    Some(Slot::Running(run)) if run.ended()
                )
            };
            if ctx.actor.kind == ActorKind::Agent || idle_ended() {
                if ctx.actor.kind == ActorKind::Agent {
                    self.shared.guard_not_waiting(&id)?;
                }
                if idle_ended()
                    || (ctx.actor.kind == ActorKind::Agent && ended())
                    || self.shared.runs().slot(&id).is_none()
                {
                    self.resume(ctx, &id, None, None).await?;
                }
            }
            self.prompt(&id, steer).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(())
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
            self.may_steer(&ctx.actor, &id, "Interrupt")?;
            shared.interrupt(&id).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(())
        }
    }

    async fn agent_stop(&self, ctx: &Ctx, p: contracts::agent::NodeId) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            let ci = shared.rail().ci_link(crate::rail::agent_id(&id)?)?;
            if let Some(link) = ci {
                return self.stop_ci(ctx, &id, &link).await;
            }
            shared.guard_reach(&ctx.actor, &id, false)?;
            shared.stop(ctx.actor.clone(), &id).await?;
            Self::touch_rail(ctx, &id)?;
            Ok(())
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
            shared.guard_reach(&ctx.actor, &id, true)?;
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
        self.shared.guard_reach(&ctx.actor, &id, true)?;
        self.changed_files(&id, to).await
    }

    async fn agent_call_paths(
        &self,
        ctx: &Ctx,
        p: contracts::agent::CallPathsParams,
    ) -> Result<contracts::agent::CallPaths, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user traces call paths"));
        }
        self.shared.guard_reach(&ctx.actor, &p.id, true)?;
        self.call_paths(&p.id, p.group, p.to, p.language).await
    }

    async fn agent_printed_commands(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::PrintedCommands, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user reads printed commands"));
        }
        self.printed_commands_read(&p.id)
            .map(|(commands, read_at)| contracts::agent::PrintedCommands { commands, read_at })
    }

    async fn agent_run_printed(
        &self,
        ctx: &Ctx,
        p: contracts::agent::RunPrintedParams,
    ) -> Result<contracts::terminal::Opened, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden(
                "only the user's click runs a printed command",
            ));
        }
        self.run_printed(ctx, p).await
    }

    async fn agent_repeat_scan(
        &self,
        ctx: &Ctx,
        p: contracts::agent::ChangedFilesParams,
    ) -> Result<contracts::agent::ScanSpots, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user scans for repeats"));
        }
        self.shared.guard_reach(&ctx.actor, &p.id, true)?;
        self.repeat_scan(&p.id, p.group).await
    }

    async fn agent_post_spots(
        &self,
        ctx: &Ctx,
        p: contracts::agent::PostSpotsParams,
    ) -> Result<(), RpcError> {
        self.shared.guard_reach(&ctx.actor, &p.id, true)?;
        if ctx.actor.kind == contracts::ActorKind::Agent && ctx.actor.id != p.id {
            return Err(RpcError::forbidden("an Agent posts only its own spots"));
        }
        self.post_spots(p).await
    }

    async fn agent_spots(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SpotsParams,
    ) -> Result<contracts::agent::Spots, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user reads the spots"));
        }
        self.shared.guard_reach(&ctx.actor, &p.id, true)?;
        self.spots(&p.id, p.group).await
    }

    async fn agent_links_header(
        &self,
        ctx: &Ctx,
        p: contracts::links::LinksHeaderParams,
    ) -> Result<(), RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user sets the Links header"));
        }
        self.shared.events.links.set_header(p.on);
        Ok(())
    }

    async fn agent_dir(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::AgentDir, RpcError> {
        let NodeId { id } = p;
        self.shared.guard_reach(&ctx.actor, &id, true)?;
        Ok(contracts::agent::AgentDir {
            path: self.dir_of(&id).await?,
        })
    }

    async fn agent_owned_changes(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::OwnedChanges, RpcError> {
        let NodeId { id } = p;
        self.shared.guard_reach(&ctx.actor, &id, true)?;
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
            } = p;
            shared.guard_reach(&ctx.actor, &id, true)?;
            self.compare_file(&id, &path, to, group).await
        }
    }

    async fn agent_remote_main(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::RemoteMain, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user asks the remote"));
        }
        self.shared.guard_reach(&ctx.actor, &p.id, true)?;
        self.remote_main(&p.id).await
    }

    async fn agent_fetch_remote_main(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::FetchedMain, RpcError> {
        if ctx.actor.kind == contracts::ActorKind::Agent {
            return Err(RpcError::forbidden("only the user fetches"));
        }
        self.shared.guard_reach(&ctx.actor, &p.id, true)?;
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
            shared.guard_reach(&ctx.actor, &id, false)?;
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
            shared.guard_reach(&ctx.actor, &id, false)?;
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
            shared.guard_reach(&ctx.actor, &id, false)?;
            let node = self
                .resume_or_start_fresh(ctx, &id, mode, permission_mode)
                .await?;
            Self::touch_rail(ctx, &id)?;
            Ok(node)
        }
    }

    async fn agent_set_model(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SetModelParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        {
            let set: SetModelParams = p;
            let id = set.id.clone();
            let node = self.set_model(ctx, set).await?;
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
        let rail = self.shared.rail();
        let node = rail.node(crate::rail::agent_id(&p.id)?)?;
        if node.kind() != NodeKind::Agent
            || (ctx.actor.kind == ActorKind::Agent
                && (node.parent.as_deref() != Some(&ctx.actor.id)
                    || rail.node(crate::rail::agent_id(&ctx.actor.id)?)?.kind()
                        != NodeKind::Workstream))
        {
            return Err(RpcError::forbidden(
                "only a Door may choose visibility for its direct Agent children",
            ));
        }
        let presented = self.shared.present(
            node,
            &self.shared.runs(),
            &rail,
            crate::rail_view::finished_of(&rail, &p.id)?,
        )?;
        if p.visibility == contracts::agent::RailVisibility::Internal
            && let Some(reason) = super::rail_view::visibility_reason(&presented)
        {
            return Err(RpcError::new(code::INVALID_PARAMS, reason));
        }
        let changed = rail.set_visibility(crate::rail::agent_id(&p.id)?, p.visibility)?;
        drop(rail);
        if changed {
            ctx.touch(contracts::Verb::Wrote, &format!("agent:{}", p.id))?;
            ctx.emit(EventData::RailChanged);
        }
        self.shared.node(&p.id)
    }

    async fn agent_snooze(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SnoozeParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        if ctx.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden("only the user snoozes an ask"));
        }
        if p.until <= (self.shared.clock)() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "the snooze time is in the past",
            ));
        }
        let node = self.shared.node(&p.id)?;
        let kind = node
            .role
            .door()
            .and_then(|door| door.status.as_ref())
            .map(|s| s.kind);
        match kind {
            _ if node.kind() != NodeKind::Agent => Err("it is not an Agent"),
            Some(contracts::Kind::NeedsYou) => Ok(()),
            Some(contracts::Kind::Blocked) => Err("it waits on another Agent"),
            Some(contracts::Kind::Error) => Err("an error is not an ask"),
            _ => Err("it holds no needs-you ask"),
        }
        .map_err(|why| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!("cannot snooze {}: {why}", p.id),
            )
        })?;
        let changed = self
            .shared
            .rail()
            .set_snoozed_until(crate::rail::agent_id(&p.id)?, Some(p.until))?;
        if changed {
            self.shared.start_snoozing();
            ctx.touch(contracts::Verb::Wrote, &format!("agent:{}", p.id))?;
            ctx.emit(EventData::RailChanged);
        }
        self.shared.node(&p.id)
    }

    async fn agent_unsnooze(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        if ctx.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden("only the user returns a snoozed ask"));
        }
        let changed = self
            .shared
            .rail()
            .set_snoozed_until(crate::rail::agent_id(&p.id)?, None)?;
        if changed {
            ctx.touch(contracts::Verb::Wrote, &format!("agent:{}", p.id))?;
            ctx.emit(EventData::RailChanged);
        }
        self.shared.node(&p.id)
    }

    async fn agent_channel_up(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let NodeId { id } = p;
            shared.channel_up(&ctx.actor, &id)?;
            Ok(())
        }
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
            shared.follow_transcript(&id, &payload);
            let stop = payload.get("hook_event_name").and_then(|e| e.as_str()) == Some("Stop");
            shared.observe(
                ctx.actor.clone(),
                &id,
                &attempt,
                Observation::Signal(payload),
            )?;
            if stop {
                shared.wake_table_read(&id);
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
            self.set_auto(ctx, choice)?;
            Ok(())
        }
    }

    async fn agent_create_mode(
        &self,
        ctx: &Ctx,
        p: contracts::agent::CreateModeParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.create_mode(ctx, p)
    }

    async fn agent_set_mode_prompt(
        &self,
        ctx: &Ctx,
        p: contracts::agent::ModePromptParams,
    ) -> Result<(), RpcError> {
        self.set_mode_prompt(ctx, p)?;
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
                shared.guard_reach(&ctx.actor, &id, true)?;
            }
            Ok(shared.rail().instructions(
                crate::rail::agent_id(&id)?,
                &shared.project_dir.to_string_lossy(),
            )?)
        }
    }

    async fn agent_links(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::links::LinkSet, RpcError> {
        let shared = &self.shared;
        shared.guard_reach(&ctx.actor, &p.id, true)?;
        Ok(shared.events.links.get(&p.id))
    }

    async fn agent_commands(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::agent::SessionCommands, RpcError> {
        let shared = &self.shared;
        shared.guard_reach(&ctx.actor, &p.id, true)?;
        let read = || match shared.runs().slot(&p.id) {
            Some(Slot::Running(run)) => {
                let view = run.view();
                Some((
                    run.attempt().to_owned(),
                    view.commands.to_vec(),
                    view.commands_asked,
                ))
            }
            _ => None,
        };
        let Some((attempt, mut commands, asked)) = read() else {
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
            let saved = shared.rail().conversation(crate::rail::agent_id(&p.id)?);
            if let Ok(Some((_, cwd))) = saved {
                self.ask_commands(&p.id, &attempt, std::path::Path::new(&cwd))
                    .await;
                commands = read().map(|(_, list, _)| list).unwrap_or_default();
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
            shared.guard_reach(&ctx.actor, &id, true)?;
            let rail = shared.rail();
            Ok(contracts::agent::SpawnPrompt {
                prompt: rail.spawn_prompt(crate::rail::agent_id(&id)?)?,
                role: rail.role(crate::rail::agent_id(&id)?)?,
            })
        }
    }

    async fn rail_create_workstream(
        &self,
        ctx: &Ctx,
        p: contracts::agent::CreateWorkstreamParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        self.create_workstream(ctx, p)
    }

    async fn rail_group(
        &self,
        ctx: &Ctx,
        p: contracts::agent::GroupParams,
    ) -> Result<contracts::agent::RailNode, RpcError> {
        if ctx.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden("only the user groups Rail selections"));
        }
        let selection: contracts::agent::GroupParams = p;
        let node = self.shared.rail().group(&selection.ids)?;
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
            shared.guard_reach(&ctx.actor, &id, true)?;
            if let Some(too_long) = name::too_long(&name) {
                return Err(RpcError::new(code::INVALID_PARAMS, too_long));
            }
            let node = {
                let mut rail = shared.rail();
                let user = ctx.actor.kind == ActorKind::User;
                // U6380c: only the user renames a row the user named.
                if !user && rail.user_named(crate::rail::agent_id(&id)?)? {
                    return Err(RpcError::forbidden(
                        "the user named this row; keep its name",
                    ));
                }
                let before = rail.node(crate::rail::agent_id(&id)?)?.base.name;
                let node = rail.rename(crate::rail::agent_id(&id)?, &name)?;
                if user {
                    rail.set_user_named(crate::rail::agent_id(&id)?)?;
                }
                // Publish before releasing Rail: both producers follow its commit order.
                if node.name != before {
                    shared.bus.emit(
                        ctx.actor.clone(),
                        EventData::RailRenamed {
                            id: node.id.clone(),
                            name: node.name.clone(),
                        },
                    );
                }
                if let Some(slot) = shared.runs().slot_mut(&id) {
                    slot.settle_name();
                }
                node
            };
            Self::touch_rail(ctx, &id)?;
            ctx.emit(EventData::RailChanged);
            shared.node(&node.id)
        }
    }

    async fn terminal_open(
        &self,
        _ctx: &Ctx,
        p: contracts::terminal::OpenParams,
    ) -> Result<contracts::terminal::Opened, RpcError> {
        self.open_terminal(p).await
    }

    async fn project_set_worktrees(
        &self,
        _ctx: &Ctx,
        p: contracts::project::SetWorktrees,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let contracts::project::SetWorktrees { on, check } = p;
            if check.as_deref() == Some("") {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "check must not be empty",
                ));
            }
            let current = shared.rail().get_worktrees()?;
            let was_on = current.on;
            let on = on.unwrap_or(was_on);
            let check = check.or(current.check);
            shared.rail().set_worktrees(&Worktrees { on, check })?;
            if on && !was_on {
                shared.refresh_remote_later();
            }
            Ok(())
        }
    }

    /// MC30: the Project's folder is on a Machine herdr-core lists, or on this Mac.
    async fn project_set_machine(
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
        shared.rail().set_machine(p.machine.as_deref())?;
        shared.git.set_machine(p.machine);
        Ok(())
    }

    async fn project_set_mcp(
        &self,
        _ctx: &Ctx,
        p: contracts::project::Mcp,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let mcp: Mcp = p;
            shared.rail().set_mcp(&mcp)?;
            Ok(())
        }
    }

    async fn project_set_prepared(
        &self,
        _ctx: &Ctx,
        p: contracts::project::Prepared,
    ) -> Result<(), RpcError> {
        {
            self.set_prepared(p).await?;
            Ok(())
        }
    }

    async fn project_import_discover(
        &self,
        ctx: &Ctx,
        p: contracts::project::ImportDiscoverParams,
    ) -> Result<contracts::project::ImportDiscovery, RpcError> {
        {
            let params: contracts::project::ImportDiscoverParams = p;
            self.import_discover(ctx, params).await
        }
    }

    async fn project_import_commit(
        &self,
        ctx: &Ctx,
        p: contracts::project::ImportCommitParams,
    ) -> Result<contracts::project::ImportResult, RpcError> {
        {
            let params: contracts::project::ImportCommitParams = p;
            self.import_commit(ctx, params).await
        }
    }

    async fn project_prepare_directory(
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

    async fn project_set_models(
        &self,
        ctx: &Ctx,
        p: contracts::project::ProjectModels,
    ) -> Result<(), RpcError> {
        let shared = &self.shared;
        {
            let settings: ProjectModels = p;
            models::check_settings(&settings)?;
            shared.rail().set_models(&settings)?;
            ctx.touch(contracts::Verb::Wrote, "project:models")?;
            Ok(())
        }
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
            let worktrees = shared.rail().get_worktrees()?;
            let models = self.project_models()?;
            let mcp = shared.rail().get_mcp()?;
            let machine = shared.rail().get_machine()?;
            let workstream_cap = shared.rail().get_workstream_cap()?;
            Ok(ProjectSettings {
                machine,
                worktrees,
                models,
                mcp,
                workstream_cap,
            })
        }
    }

    async fn project_map(&self, _ctx: &Ctx) -> Result<contracts::project::ProjectMap, RpcError> {
        let project = self.shared.project_dir.clone();
        let git = self.shared.git.clone();
        // Reads files and runs git: off the async threads, and fresh on each call (P17).
        let tracked = tokio::task::spawn_blocking(move || git.tracked_lines(&project))
            .await
            .map_err(|err| RpcError::internal(err.to_string()))?
            .map_err(RpcError::conflict)?;
        let project = self.shared.project_dir.clone();
        tokio::task::spawn_blocking(move || crate::project_map::build(&project, tracked))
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
            shared.guard_reach(&ctx.actor, &id, false)?;
            shared.rail().move_node(
                crate::rail::agent_id(&id)?,
                parent.as_deref().map(crate::rail::agent_id).transpose()?,
                index,
            )?;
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
