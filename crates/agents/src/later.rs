use super::*;
use crate::core::here;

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
        if self
            .shared
            .on_core(here!(), move |shared| {
                shared.rail().set_later(&p.ids, p.later)
            })
            .await?
        {
            ctx.emit(EventData::RailChanged);
        }
        Ok(())
    }
}
