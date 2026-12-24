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
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                let stopped = match shared.runs().slot(&target) {
                    None | Some(Slot::Gone) => true,
                    Some(Slot::Running(run)) => run.ended(),
                    Some(_) => false,
                };
                if !stopped {
                    return Ok(None);
                }
                let rail = shared.rail();
                let agent = crate::rail::agent_id(&target)?;
                let node = rail.node(agent)?;
                Ok((node.kind() == NodeKind::Agent
                    && models::adapter(node.engine().as_deref()).ok()
                        == Some(models::Adapter::ClaudeCode))
                .then(|| rail.conversation(agent))
                .transpose()?
                .flatten())
            })
            .await?;
        match saved {
            Some((conversation, _)) => Ok(!self.launcher.has_transcript(&conversation).await?),
            None => Ok(false),
        }
    }

    async fn start_again(
        &self,
        ctx: &Ctx,
        id: &str,
        permission_mode: Option<contracts::agent::PermissionMode>,
    ) -> Result<RailNode, RpcError> {
        let target = id.to_owned();
        let (node, first) = self
            .shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                let rail = shared.rail();
                let agent = crate::rail::agent_id(&target)?;
                let node = rail.node(agent)?;
                let first = order::opening(
                    node.work().as_ref(),
                    rail.spawn_prompt(agent)?.as_deref(),
                    rail.pin(agent)?.as_ref(),
                    rail.order_revision(agent)?.is_some(),
                );
                Ok((node, first))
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
}
