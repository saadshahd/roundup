use contracts::{Actor, Kind};
use rpc::RpcError;

use std::sync::Arc;

use crate::Shared;
use crate::agent::Runs;
use crate::core::{State, here};

pub(crate) fn reach_of(
    nodes: &[contracts::agent::RailNode],
    created: Vec<String>,
    m: &str,
) -> std::collections::HashSet<String> {
    let mut reach = std::collections::HashSet::new();
    let mut frontier = vec![m.to_owned()];
    for id in created {
        if id != m && reach.insert(id.clone()) {
            frontier.push(id);
        }
    }
    while let Some(parent) = frontier.pop() {
        for node in nodes
            .iter()
            .filter(|n| n.parent.as_deref() == Some(&parent))
        {
            if node.id != m && reach.insert(node.id.clone()) {
                frontier.push(node.id.clone());
            }
        }
    }
    reach
}

impl Shared {
    pub(crate) async fn guard_reach_on_core(
        self: &Arc<Self>,
        actor: &Actor,
        id: &str,
        itself: bool,
    ) -> Result<(), RpcError> {
        let (actor, id) = (actor.clone(), id.to_owned());
        self.on_state(here!(), move |state| state.guard_reach(&actor, &id, itself))
            .await
    }

    pub(crate) fn guard_reach(
        &self,
        actor: &Actor,
        id: &str,
        itself: bool,
    ) -> Result<(), RpcError> {
        State::of(self).guard_reach(actor, id, itself)
    }

    pub(crate) fn reach(&self, m: &str) -> Result<std::collections::HashSet<String>, RpcError> {
        State::of(self).reach(m)
    }
}

impl State<'_> {
    pub(crate) fn reach(&self, m: &str) -> Result<std::collections::HashSet<String>, RpcError> {
        let (nodes, created) = {
            let rail = self.rail();
            (rail.tree()?, rail.created_by(m)?)
        };
        Ok(reach_of(&nodes, created, m))
    }

    pub(crate) fn guard_reach(
        &self,
        actor: &Actor,
        id: &str,
        itself: bool,
    ) -> Result<(), RpcError> {
        self.rail().node(crate::rail::agent_id(id)?)?;
        if actor.kind != contracts::ActorKind::Agent || itself || actor.id != id {
            return Ok(());
        }
        Err(RpcError::forbidden(format!(
            "{} may not act on itself",
            self.rail().name_or_gone(id)?
        )))
    }

    pub(crate) fn guard_terminal_read(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
        pane_readable: bool,
    ) -> Result<(), RpcError> {
        if actor.kind != contracts::ActorKind::Agent || owner.is_some() || pane_readable {
            return Ok(());
        }
        let own = crate::rail::agent_id(&actor.id)
            .ok()
            .and_then(|id| self.rail().node(id).ok())
            .and_then(|node| node.terminal_id());
        if own.as_deref() == Some(terminal) {
            return Err(RpcError::forbidden(format!(
                "{} may not use its own Terminal",
                self.rail().name_or_gone(&actor.id)?
            )));
        }
        Ok(())
    }
}

impl State<'_> {
    pub(crate) fn guard_not_waiting_terminal(&self, terminal: &str) -> Result<(), RpcError> {
        self.guard_waiting(|run| run.terminal_id() == terminal)
    }

    pub(crate) fn guard_not_waiting(&self, id: &str) -> Result<(), RpcError> {
        let terminal = match self.runs().slot(id) {
            Some(crate::Slot::Running(run)) => Some(run.terminal_id().to_string()),
            _ => None,
        };
        match terminal {
            Some(terminal) => self.guard_not_waiting_terminal(&terminal),
            None => Ok(()),
        }
    }

    fn guard_waiting(&self, is_target: impl Fn(&crate::Run) -> bool) -> Result<(), RpcError> {
        let waiting = {
            let runs = self.runs();
            runs.iter().find_map(|(agent, entry)| match &entry.slot {
                crate::Slot::Running(run)
                    if is_target(run)
                        && run.view().status.as_ref().is_some_and(|status| {
                            status.kind == Kind::NeedsYou
                                && !crate::stop_asks(status.kind, &status.label)
                        }) =>
                {
                    Some(*agent)
                }
                _ => None,
            })
        };
        if let Some(agent) = waiting {
            let name = self
                .rail()
                .name(crate::rail::agent_id(&agent.to_string())?)?;
            return Err(RpcError::forbidden(format!(
                "{name} waits on the user in its Terminal"
            )));
        }
        Ok(())
    }
}

impl crate::Agents {
    pub async fn write_terminal(
        &self,
        actor: &Actor,
        terminal: &str,
        bytes: Vec<u8>,
    ) -> Result<(), RpcError> {
        let terminals = &self.shared.terminals;
        match actor.kind {
            contracts::ActorKind::User => terminals.write_user(terminal, &bytes).await,
            contracts::ActorKind::Agent => {
                let terminal_id = terminal.to_owned();
                self.shared
                    .on_state(here!(), move |state| {
                        state.guard_not_waiting_terminal(&terminal_id)
                    })
                    .await?;
                terminals
                    .write_completed(terminal, terminal::Keys::from_vec(bytes))
                    .await
            }
            _ => terminals.write(terminal, &bytes).await,
        }
    }
}
