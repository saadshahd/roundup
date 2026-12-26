use super::*;
use crate::core::here;
use contracts::workstream::AutoParams;

impl Agents {
    pub(super) async fn set_auto(&self, ctx: &Ctx, choice: AutoParams) -> Result<(), RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not change Auto"));
        }
        let changed = self
            .shared
            .on_core(here!(), move |shared| {
                let mut rail = shared.rail();
                let node = rail.node(crate::rail::agent_id(&choice.id)?)?;
                if node.kind() != NodeKind::Workstream {
                    return Err(RpcError::not_found("Workstream"));
                }
                if let Some(id) = AgentId::parse(&choice.id)
                    && rail.set_auto(id, choice.auto)?
                {
                    return Ok(Some(choice));
                }
                Ok(None)
            })
            .await?;
        if let Some(choice) = changed {
            ctx.emit(EventData::WorkstreamUpdated(choice));
        }
        Ok(())
    }
}
