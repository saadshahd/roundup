use super::*;
use crate::core::{State, here};

impl Agents {
    pub(super) async fn may_steer(
        &self,
        actor: &Actor,
        id: &str,
        verb: &str,
    ) -> Result<(), RpcError> {
        if actor.kind == ActorKind::Ext {
            let wire = id.to_owned();
            let name = self
                .shared
                .on_state(here!(), move |state| -> Result<String, RpcError> {
                    Ok(state.rail().name_or_gone(&wire)?)
                })
                .await?;
            return Err(RpcError::forbidden(format!(
                "{} may not {verb} {name}",
                actor.id
            )));
        }
        self.shared.guard_reach_on_core(actor, id, false).await
    }

    pub async fn guard_reach(&self, actor: &Actor, id: &str, itself: bool) -> Result<(), RpcError> {
        self.shared.guard_reach_on_core(actor, id, itself).await
    }

    pub async fn guard_terminal_read(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
        pane_readable: bool,
    ) -> Result<(), RpcError> {
        let (actor, terminal, owner) =
            (actor.clone(), terminal.to_owned(), owner.map(str::to_owned));
        self.shared
            .on_state(here!(), move |state| {
                state.guard_terminal_read(&actor, &terminal, owner.as_deref(), pane_readable)
            })
            .await
    }

    pub async fn not_a_terminal(&self, actor: &Actor, id: &str) -> RpcError {
        let (actor, id) = (actor.clone(), id.to_owned());
        self.shared
            .on_state(here!(), move |state| not_a_terminal(state, &actor, &id))
            .await
    }

    pub async fn agent_named(&self, actor: &Actor, name: &str) -> Option<String> {
        let (actor, name) = (actor.clone(), name.to_lowercase());
        self.shared
            .on_state(here!(), move |state| {
                let nodes = state.rail().tree().ok()?;
                let reach = match actor.kind == contracts::ActorKind::Agent {
                    true => Some(state.reach(&actor.id).ok()?),
                    false => None,
                };
                nodes
                    .into_iter()
                    .filter(|node| node.kind() == NodeKind::Agent)
                    .filter(|node| node.name.to_lowercase() == name)
                    .find(|node| reach.as_ref().is_none_or(|r| r.contains(&node.id)))
                    .map(|node| node.id.clone())
            })
            .await
    }

    pub async fn guard_terminal_close(&self, terminal: &str) -> Result<(), RpcError> {
        let terminal = terminal.to_owned();
        self.shared
            .on_state(here!(), move |state| guard_terminal_close(state, &terminal))
            .await
    }
}

fn not_a_terminal(state: &State<'_>, actor: &Actor, id: &str) -> RpcError {
    let mut message = format!(
        "not found: terminal {id}; a Terminal id is the terminal_id of rail.tree, not an Agent id"
    );
    let nodes = state.rail().tree().ok();
    let named = nodes.and_then(|nodes| {
        let node = nodes
            .into_iter()
            .find(|node| node.id == id && node.kind() == NodeKind::Agent)?;
        let in_reach = actor.kind != contracts::ActorKind::Agent
            || state.reach(&actor.id).is_ok_and(|reach| reach.contains(id));
        in_reach.then_some(node)
    });
    if named.is_none() {
        message.push_str(
                "; the Terminal may have ended and been removed since rail.tree was read, so read rail.tree again for the current terminal_id of each Agent",
            );
    }
    if let Some(node) = named {
        match node.terminal_id() {
            Some(terminal) => message.push_str(&format!(
                "; Agent {id} is {name} and its terminal_id is {terminal}",
                name = node.name
            )),
            None => message.push_str(&format!(
                "; Agent {id} is {name} and has no running Terminal",
                name = node.name
            )),
        }
    }
    RpcError::new(code::NOT_FOUND, message)
}

fn guard_terminal_close(state: &State<'_>, terminal: &str) -> Result<(), RpcError> {
    let owner = state.rail().tree()?.into_iter().find(|node| {
        node.kind() == NodeKind::Agent && node.terminal_id().as_deref() == Some(terminal)
    });
    match owner {
        Some(node) => Err(RpcError::new(
            code::INVALID_PARAMS,
            format!(
                "terminal {terminal} belongs to Agent {id}; stop it with `rup agent stop {id}`",
                id = node.id
            ),
        )),
        None => Ok(()),
    }
}
