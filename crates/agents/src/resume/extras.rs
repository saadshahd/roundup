use super::*;
use crate::core::here;

impl Agents {
    pub(crate) async fn add_extras(
        &self,
        ctx: &Ctx,
        ExtrasAddParams { id, extras }: ExtrasAddParams,
    ) -> Result<RailNode, RpcError> {
        self.shared
            .guard_reach_on_core(&ctx.actor, &id, false)
            .await?;
        {
            let target = id.clone();
            self.shared
                .on_core(here!(), move |shared| {
                    shared.rail().node(crate::rail::agent_id(&target)?)
                })
                .await?;
        }
        let lean = Launcher::load_lean(&self.dir, &id)?;
        claude_code::extras::resolve(&self.launcher.extras_sources(self.project_dir()), &extras)?;
        let Some(mut lean) = lean else {
            return self.shared.node_on_core(&id).await;
        };
        let target = id.clone();
        let live = self
            .shared
            .on_core(here!(), move |shared| -> Result<bool, RpcError> {
                let live = match shared.runs().slot(&target) {
                    Some(Slot::Running(run)) => !run.ended(),
                    Some(_) => {
                        return Err(RpcError::conflict(format!(
                            "{target} is starting or stopping"
                        )));
                    }
                    None => false,
                };
                if live
                    && !shared
                        .rail()
                        .has_conversation(crate::rail::agent_id(&target)?)?
                {
                    return Err(RpcError::conflict(format!(
                        "{target} has no saved conversation yet to resume with the extras"
                    )));
                }
                Ok(live)
            })
            .await?;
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
                let target = id.clone();
                self.shared
                    .on_core(here!(), move |shared| shared.abandon_relaunch(&target))
                    .await;
            }
            resumed?;
        }
        ctx.emit(EventData::RailChanged);
        self.shared.node_on_core(&id).await
    }
}
