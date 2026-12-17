use super::*;

impl Agents {
    pub(super) async fn rail_set_later(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SetLaterParams,
    ) -> Result<(), RpcError> {
        if ctx.actor.kind != ActorKind::User {
            return Err(RpcError::forbidden("only the user moves items to Later"));
        }
        if self.shared.rail().set_later(&p.ids, p.later)? {
            ctx.emit(EventData::RailChanged);
        }
        Ok(())
    }
}
