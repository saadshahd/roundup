use contracts::agent::Role;

use super::*;
use crate::core::here;

const SNOOZE_RETRY_MS: i64 = 60_000;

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
        if let Some(until) = p.until.filter(|_| p.later)
            && until <= (self.shared.clock)()
        {
            return Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!("cannot snooze until {until}: that time is not later than now"),
            ));
        }
        if self
            .shared
            .on_state(here!(), move |state| {
                state.rail().set_later(&p.ids, p.later, p.until)
            })
            .await?
        {
            ctx.emit(EventData::RailChanged);
        }
        self.shared.rail_view.snoozes.notify_one();
        Ok(())
    }

    pub(super) async fn rail_set_settled(
        &self,
        ctx: &Ctx,
        p: contracts::agent::SetSettledParams,
    ) -> Result<(), RpcError> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden("an Extension may not settle items"));
        }
        if self
            .shared
            .on_state(here!(), move |state| {
                let tree = state.shared().refreshed_tree()?;
                let mut targets = Vec::with_capacity(p.ids.len());
                for wire in &p.ids {
                    let refuse = |why: &str| {
                        RpcError::new(
                            rpc::code::INVALID_PARAMS,
                            format!("cannot settle {wire}: {why}"),
                        )
                    };
                    let takes = tree
                        .iter()
                        .find(|node| &node.id == wire)
                        .is_some_and(|node| match &node.role {
                            Role::Workstream(_) => true,
                            Role::Agent(agent) => agent.mode_prompt.is_none(),
                            Role::Group(_) | Role::Extension(_) => false,
                        });
                    if !takes {
                        return Err(refuse("it is neither an Agent nor a Workstream"));
                    }
                    if p.settled && works(&tree, wire) {
                        return Err(refuse("something in it is working"));
                    }
                    targets.push(crate::rail::agent_id(wire)?);
                }
                Ok::<_, RpcError>(state.rail().set_settled(&targets, p.settled)?)
            })
            .await?
        {
            ctx.emit(EventData::RailChanged);
        }
        Ok(())
    }

    pub async fn end_snoozes(&self) {
        let me = self.shared.me.clone();
        loop {
            let Some(shared) = me.upgrade() else {
                return;
            };
            let (ended, next) = shared
                .on_state(here!(), |state| {
                    let rail = state.rail();
                    (
                        rail.end_snoozes((state.shared().clock)()),
                        rail.next_snooze_end(),
                    )
                })
                .await;
            let now = (shared.clock)();
            let next = match ended {
                Ok(ended) => {
                    if ended {
                        shared.announce(Actor::daemon(), EventData::RailChanged);
                    }
                    next.unwrap_or_else(|error| {
                        log::warn!("agents: could not read the next snooze: {error}");
                        None
                    })
                }
                Err(error) => {
                    log::warn!("agents: could not end a snooze: {error}");
                    Some(now.saturating_add(SNOOZE_RETRY_MS))
                }
            };
            let changed = Arc::clone(&shared.rail_view.snoozes);
            drop(shared);
            match next {
                Some(at) => tokio::select! {
                    () = changed.notified() => {}
                    () = crate::wall_clock::until(at, now) => {}
                },
                None => changed.notified().await,
            }
        }
    }
}

fn works(tree: &[RailNode], id: &str) -> bool {
    tree.iter().any(|node| {
        node.status()
            .is_some_and(|status| status.kind == Kind::Working)
            && (node.id == id || node.ancestors(tree).any(|above| above.id == id))
    })
}
