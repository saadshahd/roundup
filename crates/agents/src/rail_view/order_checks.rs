use super::*;

pub(crate) fn valid_explicit_order(order: Order) -> Result<Order, RpcError> {
    order
        .validate()
        .map_err(|message| RpcError::new(code::INVALID_PARAMS, message))?;
    Ok(order.cut_title())
}

pub(crate) fn cut_title(title: String) -> String {
    let cut = Order::Work {
        title: Some(title),
        ask: String::new(),
        done: None,
        limits: vec![],
    }
    .cut_title();
    match cut {
        Order::Work {
            title: Some(title), ..
        } => title,
        _ => String::new(),
    }
}

pub(crate) fn valid_order(order: &Order) -> Result<(), RpcError> {
    order
        .validate()
        .map_err(|message| RpcError::new(code::INVALID_PARAMS, message))
}

pub(crate) fn visibility_reason(node: &RailNode) -> Option<&'static str> {
    visibility_protection(node.status().map(|s| s.kind))
}

pub(crate) fn visibility_protection(kind: Option<Kind>) -> Option<&'static str> {
    match kind {
        Some(Kind::NeedsYou) => Some("native attention is active"),
        Some(Kind::Error) => Some("error is active"),
        _ => None,
    }
}

impl Shared {
    pub(super) fn store_order(
        &self,
        actor: &Actor,
        id: &str,
        order: &Order,
        captured: Option<&contracts::agent::CapturedOrder>,
    ) -> Result<RailNode, RpcError> {
        let mut rail = self.rail();
        let agent = crate::rail::agent_id(id)?;
        rail.node(agent)?;
        let allowed = match actor.kind {
            ActorKind::User => true,
            // O13: a Door sets the order only of an Agent it, or an Agent under it, spawned.
            ActorKind::Agent => {
                actor.id == id
                    || match crate::rail::agent_id(&actor.id) {
                        Ok(door) => rail.spawned_under(agent, door)?,
                        Err(_) => false,
                    }
            }
            ActorKind::Ext | ActorKind::Guest => false,
        };
        if !allowed {
            return Err(RpcError::forbidden(format!(
                "{} may not set the order of {}",
                if actor.kind == ActorKind::Agent {
                    rail.name_or_gone(&actor.id)?
                } else {
                    actor.id.clone()
                },
                rail.name_or_gone(id)?
            )));
        }
        Ok(rail.set_order(agent, order, captured)?)
    }

    pub(super) fn hint_order(
        &self,
        id: &str,
        attempt: &str,
        text: String,
    ) -> Result<(String, Option<String>), RpcError> {
        let mut rail = self.rail();
        let agent = crate::rail::agent_id(id)?;
        let Some(revision) = rail.order_revision(agent)? else {
            return Ok((text, None));
        };
        let (delivery, kept) = rail.prepare_hinted(agent, &revision, attempt, &text, false)?;
        Ok((kept, Some(delivery)))
    }
}
