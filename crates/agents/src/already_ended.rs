use contracts::{Actor, ActorKind, Kind};
use rpc::RpcError;

use std::sync::Arc;

use crate::Shared;
use crate::agent::{Runs, Slot};
use crate::core::here;

impl Shared {
    pub(crate) async fn already_ended(
        self: &Arc<Self>,
        actor: &Actor,
        id: &str,
    ) -> Result<Option<contracts::agent::StopReply>, RpcError> {
        let actor = actor.clone();
        let id = id.to_owned();
        self.on_state(here!(), move |state| {
            state.shared().already_ended_now(&actor, &id)
        })
        .await
    }

    fn already_ended_now(
        &self,
        actor: &Actor,
        id: &str,
    ) -> Result<Option<contracts::agent::StopReply>, RpcError> {
        let agent = crate::rail::agent_id(id)?;
        let found = self.rail().node(agent);
        let node = match found {
            Ok(node) => node,
            Err(_) if agent.get() <= self.rail().last_id()? => {
                if actor.kind != ActorKind::User {
                    log::info!(
                        "agents: {:?} {} stopped {id}, already removed: no-op",
                        actor.kind,
                        actor.id
                    );
                }
                return Ok(Some(contracts::agent::StopReply {
                    already_ended: Some(format!("{id} already ended (removed)")),
                }));
            }
            Err(gone) => return Err(gone.into()),
        };
        self.guard_reach(actor, id, false)?;
        let live = node.terminal_id().is_some()
            || self
                .runs()
                .slot(id)
                .is_some_and(|slot| !matches!(slot, Slot::Running(run) if run.ended()));
        let kind = self
            .runs()
            .slot(id)
            .and_then(|slot| match slot {
                Slot::Running(run) => run.view().status.as_ref().map(|status| status.kind),
                _ => None,
            })
            .or_else(|| node.status().map(|status| status.kind));
        Ok(match kind {
            Some(kind @ (Kind::Done | Kind::Error)) if !live => Some(contracts::agent::StopReply {
                already_ended: Some(format!(
                    "{} already ended ({})",
                    node.name,
                    format!("{kind:?}").to_lowercase()
                )),
            }),
            _ => None,
        })
    }
}
