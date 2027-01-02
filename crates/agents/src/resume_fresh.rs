use super::*;
use crate::core::here;

impl Agents {
    pub(super) async fn resume_or_start_fresh(
        &self,
        ctx: &Ctx,
        id: &str,
        mode: Option<contracts::agent::ResumeMode>,
        permission_mode: Option<contracts::agent::PermissionMode>,
    ) -> Result<RailNode, RpcError> {
        if self.saved_without_transcript(id).await? {
            models::check_permissions(&ctx.actor, permission_mode)?;
            return self.start_again(ctx, id, permission_mode).await;
        }
        self.resume(ctx, id, mode, permission_mode).await
    }

    async fn saved_without_transcript(&self, id: &str) -> Result<bool, RpcError> {
        let target = id.to_owned();
        let saved = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let stopped = match state.runs().slot(&target) {
                    None | Some(Slot::Gone) => true,
                    Some(Slot::Running(run)) => run.ended(),
                    Some(_) => false,
                };
                if !stopped {
                    return Ok(None);
                }
                let rail = state.rail();
                let agent = crate::rail::agent_id(&target)?;
                let node = rail.node(agent)?;
                if node.kind() != NodeKind::Agent {
                    return Ok(None);
                }
                let saved = rail.conversation(agent)?;
                Ok(models::adapter(node.engine().as_deref()).ok().zip(saved))
            })
            .await?;
        match saved {
            Some((models::Adapter::ClaudeCode, (conversation, _))) => {
                Ok(!self.launcher.has_transcript(&conversation).await?)
            }
            Some((models::Adapter::Codex, (conversation, _))) => {
                let holds = crate::lane::unlaned()
                    .blocking(move || {
                        crate::codex::has_session(|name| std::env::var_os(name), &conversation)
                    })
                    .await;
                Ok(holds.is_ok_and(|holds| !holds))
            }
            _ => Ok(false),
        }
    }

    async fn start_again(
        &self,
        ctx: &Ctx,
        id: &str,
        permission_mode: Option<contracts::agent::PermissionMode>,
    ) -> Result<RailNode, RpcError> {
        let waits = self.first_order_waits(id).await?;
        let target = id.to_owned();
        let (node, first) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let rail = state.rail();
                let agent = crate::rail::agent_id(&target)?;
                let node = rail.node(agent)?;
                let first = order::opening(
                    node.work().as_ref(),
                    rail.spawn_prompt(agent)?.as_deref(),
                    rail.pin(agent)?.as_ref(),
                    rail.order_revision(agent)?.is_some(),
                );
                Ok((node, first.filter(|_| !waits)))
            })
            .await?;
        let params = StartDoorParams {
            prompt: None,
            id: id.to_owned(),
            model: node.model(),
            effort: node.effort(),
            permission_mode: permission_mode.or_else(|| self.launcher.selected_permission_mode(id)),
            engine: node.engine(),
            cols: None,
            rows: None,
        };
        self.start_with_role(
            ctx,
            params,
            crate::door::First::Prompt(first.unwrap_or_default()),
            true,
            Role::Agent,
            NodeKind::Agent,
        )
        .await
    }

    async fn first_order_waits(&self, id: &str) -> Result<bool, RpcError> {
        let wire = id.to_owned();
        let stored = self
            .shared
            .on_state(here!(), move |state| {
                state
                    .rail()
                    .first_order_message(crate::rail::agent_id(&wire)?)
            })
            .await?;
        Ok(match stored {
            Some(message) => self.shared.wiring.message_waits(message).await,
            None => false,
        })
    }
}
