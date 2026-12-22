//! U8825b: resuming an Agent whose conversation Claude Code never saved starts it fresh.

use super::*;

impl Agents {
    /// `agent.resume`: continue the saved conversation, or, when Claude Code saved none because
    /// the program ended before its first prompt, start the Agent again fresh (U8825b).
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

    /// U8825b: whether Agent `id`, with no program running, holds a saved conversation that
    /// Claude Code never wrote a transcript for, because the program ended before its first prompt.
    async fn saved_without_transcript(&self, id: &str) -> Result<bool, RpcError> {
        let stopped = match self.shared.runs().slot(id) {
            None | Some(Slot::Gone) => true,
            Some(Slot::Running(run)) => run.ended(),
            Some(_) => false,
        };
        if !stopped {
            return Ok(false);
        }
        let saved = {
            let rail = self.shared.rail();
            let agent = crate::rail::agent_id(id)?;
            let node = rail.node(agent)?;
            (node.kind() == NodeKind::Agent
                && models::adapter(node.engine().as_deref()).ok()
                    == Some(models::Adapter::ClaudeCode))
            .then(|| rail.conversation(agent))
            .transpose()?
            .flatten()
        };
        match saved {
            Some((conversation, _)) => Ok(!self.launcher.has_transcript(&conversation).await?),
            None => Ok(false),
        }
    }

    /// U8825b: start Agent `id` again with no conversation to continue: its order, Worktree and
    /// choices are the ones it had.
    async fn start_again(
        &self,
        ctx: &Ctx,
        id: &str,
        permission_mode: Option<contracts::agent::PermissionMode>,
    ) -> Result<RailNode, RpcError> {
        let (node, first) = {
            let rail = self.shared.rail();
            let agent = crate::rail::agent_id(id)?;
            let node = rail.node(agent)?;
            let first = order::opening(
                node.work().as_ref(),
                rail.spawn_prompt(agent)?.as_deref(),
                rail.pin(agent)?.as_ref(),
                rail.order_revision(agent)?.is_some(),
            );
            (node, first)
        };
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
