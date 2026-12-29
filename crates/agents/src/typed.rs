use std::sync::atomic::Ordering;

use super::*;
use crate::core::here;

pub trait RailRead: Send + Sync {
    fn tree(&self) -> Result<Vec<RailNode>, RpcError>;

    fn settled_tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.tree()
    }
}

impl RailRead for Agents {
    fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        Agents::tree(self)
    }

    fn settled_tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.shared.settled_tree()
    }
}

impl Agents {
    pub fn rail_mark(&self) -> u64 {
        self.shared.rail_view.moved.load(Ordering::SeqCst)
    }

    pub fn settle_since(&self, mark: u64) {
        if self.rail_mark() != mark {
            self.shared.settle();
        }
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hold_publishing(&self) -> impl Sized + '_ {
        self.shared.rail_view.publishing.lock()
    }

    pub async fn unlocked(&self) {
        self.shared
            .on_core(here!(), |shared| {
                drop(shared.rail());
                drop(shared.runs());
            })
            .await;
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hold_rail(&self) -> impl Sized + '_ {
        self.shared.rail()
    }

    #[cfg(any(test, feature = "test-support"))]
    pub fn hold_runs(&self) -> impl Sized + '_ {
        self.shared.runs()
    }

    pub fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.shared.tree()
    }

    pub async fn start_door_node(
        &self,
        ctx: &Ctx,
        start: StartDoorParams,
    ) -> Result<RailNode, RpcError> {
        let id = start.id.clone();
        self.shared
            .guard_reach_on_core(&ctx.actor, &id, false)
            .await?;
        let door = self.start_door(ctx, start).await?;
        Self::touch_rail(ctx, &id)?;
        Ok(door)
    }

    pub async fn door_switches(&self, id: &str, engine: Option<&str>) -> Result<bool, RpcError> {
        let Some(named) = engine.filter(|named| *named != models::AUTO) else {
            return Ok(false);
        };
        let agent = crate::rail::agent_id(id)?;
        let named = named.to_owned();
        self.shared
            .on_core(here!(), move |shared| -> Result<bool, RpcError> {
                let rail = shared.rail();
                let parked = rail.node(agent)?;
                let parked_engine = parked.engine().unwrap_or_else(models::current);
                Ok(parked.kind() == NodeKind::Workstream
                    && rail.has_conversation(agent)?
                    && named != parked_engine)
            })
            .await
    }

    pub async fn start_switched_door(
        &self,
        ctx: &Ctx,
        start: StartDoorParams,
        prompt: String,
    ) -> Result<RailNode, RpcError> {
        let id = start.id.clone();
        self.shared
            .guard_reach_on_core(&ctx.actor, &id, false)
            .await?;
        let door = self.start_door_fresh(ctx, start, prompt).await?;
        Self::touch_rail(ctx, &id)?;
        Ok(door)
    }

    pub async fn create_workstream(
        &self,
        ctx: &Ctx,
        request: CreateWorkstreamParams,
    ) -> Result<RailNode, RpcError> {
        let CreateWorkstreamParams {
            start_attribution,
            name,
            parent,
            order,
        } = request;
        if start_attribution.is_some() && ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not supply start attribution",
            ));
        }
        let order = order.map(valid_explicit_order).transpose()?;
        let typed = ctx.actor.kind == ActorKind::User && !name::is_workstream_placeholder(&name);
        let creator = (ctx.actor.kind == ActorKind::Agent).then(|| ctx.actor.id.clone());
        let attribution = start_attribution.clone();
        let node = self
            .shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                let node = shared.rail().insert_ordered(
                    NodeKind::Workstream,
                    &name,
                    parent.as_deref(),
                    None,
                    order.as_ref(),
                    attribution.as_ref(),
                )?;
                if typed {
                    shared
                        .rail()
                        .set_user_named(crate::rail::agent_id(&node.id)?)?;
                }
                if let Some(creator) = creator {
                    shared
                        .rail()
                        .set_creator(crate::rail::agent_id(&node.id)?, &creator)?;
                }
                Ok(node)
            })
            .await?;
        Self::touch_creation(ctx, &node.id, start_attribution.as_ref())?;
        ctx.emit(EventData::RailChanged);
        let id = node.id.clone();
        self.shared
            .on_core(here!(), move |shared| shared.node(&id))
            .await
    }

    pub async fn remove_node(
        &self,
        ctx: &Ctx,
        request: contracts::agent::RemoveParams,
    ) -> Result<Option<contracts::agent::Removal>, RpcError> {
        let removed = self.remove_node_unsettled(ctx, request).await;
        if removed.is_err() {
            let _ = self.shared.refreshed_tree();
        }
        removed
    }

    async fn remove_node_unsettled(
        &self,
        ctx: &Ctx,
        request: contracts::agent::RemoveParams,
    ) -> Result<Option<contracts::agent::Removal>, RpcError> {
        let shared = &self.shared;
        let contracts::agent::RemoveParams {
            id,
            operation,
            scope,
        } = request;
        if operation.is_some() {
            return Err(RpcError::forbidden(
                "reversible removal requires the Project Daemon",
            ));
        }
        let scope = scope.unwrap_or_default();
        let (wire, actor) = (id.clone(), ctx.actor.clone());
        let kind = shared
            .on_core(here!(), move |shared| -> Result<_, RpcError> {
                shared.guard_reach(&actor, &wire, false)?;
                Ok(shared.rail().node(crate::rail::agent_id(&wire)?)?.kind())
            })
            .await?;
        if scope == RemoveScope::All && kind != NodeKind::Workstream {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "scope all requires a Workstream",
            ));
        }
        if kind == NodeKind::Workstream {
            let removal = shared
                .remove_workstream(ctx.actor.clone(), &id, scope)
                .await?;
            for item in &removal.removed {
                Self::touch_rail(ctx, &item.id)?;
            }
            for item in &removal.kept {
                Self::touch_rail(ctx, &item.id)?;
            }
            Self::touch_rail(ctx, &id)?;
            return Ok(Some(removal));
        }
        shared.remove(ctx.actor.clone(), &id).await?;
        Self::touch_rail(ctx, &id)?;
        Ok(None)
    }
}
