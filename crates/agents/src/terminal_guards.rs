use super::*;

impl Agents {
    /// H11, H13, M7: the user, or an Agent for any other node (AP4), may Steer or Interrupt; an
    /// Extension may not.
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

    /// M7: a missing node is NOT_FOUND; otherwise an Agent needs Reach, or its own id
    /// when `itself` permits it. This is the same check the Agent's command dispatch uses.
    pub fn guard_reach(&self, actor: &Actor, id: &str, itself: bool) -> Result<(), RpcError> {
        self.shared.guard_reach(actor, id, itself)
    }

    /// M13, B54: whether `actor` may use Terminal `terminal`, whose `owner` is as `terminal.list` says;
    /// `pane_readable` lets an ownerless pane of an Agent in its Reach through, as a read does.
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

    /// B53: whether `actor` may ask the App to show Terminal `terminal`.
    pub fn guard_terminal_show(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
    ) -> Result<(), RpcError> {
        self.shared.guard_terminal_show(actor, terminal, owner)
    }

    /// M14: whether `actor` may set the Route in `params`.
    pub fn guard_route(&self, actor: &Actor, params: &Value) -> Result<(), RpcError> {
        self.shared.guard_route(actor, params)
    }
}
