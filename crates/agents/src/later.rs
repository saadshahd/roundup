use super::*;

impl Agents {
    pub(super) async fn rail_set_later(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SetLaterParams,
    ) -> Result<(), RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not move items to Later",
            ));
        }
        if self.shared.rail().set_later(&p.ids, p.later)? {
            ctx.emit(EventData::RailChanged);
        }
        Ok(())
    }
}
