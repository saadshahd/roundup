use super::*;
use crate::core::here;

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
                .on_core(here!(), move |shared| {
                    shared.rail().name_or_gone(&wire).map_err(RpcError::from)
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
            .on_core(here!(), move |shared| {
                shared.guard_terminal_read(&actor, &terminal, owner.as_deref(), pane_readable)
            })
            .await
    }

    pub async fn not_a_terminal(&self, actor: &Actor, id: &str) -> RpcError {
        let (actor, id) = (actor.clone(), id.to_owned());
        self.shared
            .on_core(here!(), move |shared| not_a_terminal(shared, &actor, &id))
            .await
    }

    pub async fn guard_terminal_close(&self, terminal: &str) -> Result<(), RpcError> {
        let terminal = terminal.to_owned();
        self.shared
            .on_core(here!(), move |shared| {
                guard_terminal_close(shared, &terminal)
            })
            .await
    }
}

fn not_a_terminal(shared: &Shared, actor: &Actor, id: &str) -> RpcError {
    let mut message = format!(
        "not found: terminal {id}; a Terminal id is the terminal_id of rail.tree, not an Agent id"
    );
    let nodes = shared.rail().tree().ok();
    let named = nodes.and_then(|nodes| {
        let node = nodes
            .into_iter()
            .find(|node| node.id == id && node.kind() == NodeKind::Agent)?;
        let in_reach = actor.kind != contracts::ActorKind::Agent
            || shared
                .reach(&actor.id)
                .is_ok_and(|reach| reach.contains(id));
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

fn guard_terminal_close(shared: &Shared, terminal: &str) -> Result<(), RpcError> {
    let owner = shared.rail().tree()?.into_iter().find(|node| {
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
