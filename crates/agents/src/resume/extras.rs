use super::*;

impl Agents {
    pub(crate) async fn add_extras(
        &self,
        ctx: &Ctx,
        ExtrasAddParams { id, extras }: ExtrasAddParams,
    ) -> Result<RailNode, RpcError> {
        self.shared.guard_reach(&ctx.actor, &id, false)?;
        self.shared.rail().node(crate::rail::agent_id(&id)?)?;
        let Some(mut lean) = Launcher::load_lean(&self.dir, &id)? else {
            return Err(RpcError::conflict(format!(
                "{id} keeps the user's full setup: it was not started by an Agent"
            )));
        };
        claude_code::extras::resolve(&self.launcher.extras_sources(self.project_dir()), &extras)?;
        let live = match self.shared.runs().slot(&id) {
            Some(Slot::Running(run)) => !run.ended(),
            Some(_) => return Err(RpcError::conflict(format!("{id} is starting or stopping"))),
            None => false,
        };
        if live
            && !self
                .shared
                .rail()
                .has_conversation(crate::rail::agent_id(&id)?)?
        {
            return Err(RpcError::conflict(format!(
                "{id} has no saved conversation yet to resume with the extras"
            )));
        }
        lean.extras = claude_code::extras::merged(&lean.extras, &extras);
        lean.fresh_brief = true;
        if live {
            self.shared
                .stop_for_relaunch(ctx.actor.clone(), &id)
                .await?;
        }
        Launcher::save_lean(&self.dir, &id, &lean)?;
        if live {
            let resumed = self
                .resume_saved(
                    ctx,
                    &id,
                    RESUME_ACK_BOUND,
                    self.launcher.selected_permission_mode(&id),
                    self.default_terminal_size(),
                )
                .await;
            if resumed.is_err() {
                self.shared.abandon_relaunch(&id);
            }
            resumed?;
        }
        ctx.emit(EventData::RailChanged);
        self.shared.node(&id)
    }
}
