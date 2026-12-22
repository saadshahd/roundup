use super::*;

impl Agents {
    pub(super) fn may_steer(&self, actor: &Actor, id: &str, verb: &str) -> Result<(), RpcError> {
        if actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(format!(
                "{} may not {verb} {}",
                actor.id,
                self.rail_name(id)?
            )));
        }
        self.shared.guard_reach(actor, id, false)
    }

    pub fn guard_reach(&self, actor: &Actor, id: &str, itself: bool) -> Result<(), RpcError> {
        self.shared.guard_reach(actor, id, itself)
    }

    pub fn guard_terminal_read(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
        pane_readable: bool,
    ) -> Result<(), RpcError> {
        self.shared
            .guard_terminal_read(actor, terminal, owner, pane_readable)
    }

    pub fn not_a_terminal(&self, actor: &Actor, id: &str) -> RpcError {
        let mut message = format!(
            "not found: terminal {id}; a Terminal id is the terminal_id of rail.tree, not an Agent id"
        );
        let nodes = self.shared.rail().tree().ok();
        let is_agent = nodes.as_ref().is_some_and(|nodes| {
            nodes
                .iter()
                .any(|node| node.id == id && node.kind() == NodeKind::Agent)
        });
        if !is_agent {
            message.push_str(
                "; the Terminal may have ended and been removed since rail.tree was read, so read rail.tree again for the current terminal_id of each Agent",
            );
        }
        let named = nodes.and_then(|nodes| {
            let node = nodes
                .into_iter()
                .find(|node| node.id == id && node.kind() == NodeKind::Agent)?;
            let in_reach = actor.kind != contracts::ActorKind::Agent
                || self
                    .shared
                    .reach(&actor.id)
                    .is_ok_and(|reach| reach.contains(id));
            in_reach.then_some(node)
        });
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

    pub fn guard_terminal_close(&self, terminal: &str) -> Result<(), RpcError> {
        let owner = self.shared.rail().tree()?.into_iter().find(|node| {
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

    pub fn guard_terminal_show(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
    ) -> Result<(), RpcError> {
        self.shared.guard_terminal_show(actor, terminal, owner)
    }

    pub fn guard_route(&self, actor: &Actor, params: &Value) -> Result<(), RpcError> {
        self.shared.guard_route(actor, params)
    }
}
