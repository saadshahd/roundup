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

    pub(super) async fn relaunch(
        &self,
        ctx: &Ctx,
        id: &str,
        ack_bound: Duration,
    ) -> Result<RailNode, RpcError> {
        let permission_mode = self.launcher.selected_permission_mode(id);
        if self.saved_without_transcript(id).await? {
            return self.start_again(ctx, id, permission_mode).await;
        }
        let size = self.default_terminal_size();
        self.resume_saved(ctx, id, ack_bound, permission_mode, size)
            .await
    }

    pub(super) async fn saved_without_transcript(&self, id: &str) -> Result<bool, RpcError> {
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
                if !matches!(node.kind(), NodeKind::Agent | NodeKind::Workstream) {
                    return Ok(None);
                }
                let saved = rail.conversation(agent)?;
                Ok(models::adapter(node.engine().as_deref()).ok().zip(saved))
            })
            .await?;
        let Some((adapter, (conversation, _))) = saved else {
            return Ok(false);
        };
        if adapter == models::Adapter::ClaudeCode {
            return Ok(!self.launcher.has_transcript(&conversation).await?);
        }
        let holds = crate::lane::unlaned()
            .blocking(move || {
                let var = |name: &str| std::env::var_os(name);
                match adapter {
                    models::Adapter::Codex => crate::codex::has_session(var, &conversation).ok(),
                    models::Adapter::Agy => crate::agy::has_conversation(var, &conversation).ok(),
                    models::Adapter::OpenCode => crate::opencode::has_session(&var, &conversation),
                    models::Adapter::ClaudeCode => None,
                }
            })
            .await;
        Ok(holds == Some(false))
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
                let first = if node.kind() == NodeKind::Workstream {
                    crate::door::First::Saved
                } else {
                    let opening = order::opening(
                        node.work().as_ref(),
                        rail.spawn_prompt(agent)?.as_deref(),
                        rail.pin(agent)?.as_ref(),
                        rail.order_revision(agent)?.is_some(),
                    );
                    crate::door::First::Prompt(opening.filter(|_| !waits).unwrap_or_default())
                };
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
        let kind = node.kind();
        let role = match kind {
            NodeKind::Workstream => Role::Door,
            _ => Role::Agent,
        };
        self.start_with_role(ctx, params, first, true, role, kind)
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
