use super::*;
use crate::field::Field;
use crate::rail_index::RailIndex;

impl Daemon {
    pub(crate) fn action_actor(&self, conn: &Conn) -> Actor {
        let actor = self.terminal_writer(conn);
        if actor.kind == ActorKind::Agent {
            actor
        } else {
            conn.actor.clone()
        }
    }

    pub(crate) fn guard_spawn(&self, conn: &Conn, params: &Value) -> Result<(), RpcError> {
        let sent = |key: &str| params.get(key).is_some_and(|value| !value.is_null());
        let settings = sent("settings");
        if !settings && !sent("permissionMode") {
            return Ok(());
        }
        if settings && conn.actor.kind != ActorKind::User && !conn.settings_granted {
            return Err(RpcError::forbidden(
                "only the user or an Extension approved for agents.settings starts an Agent with settings",
            ));
        }
        Ok(())
    }

    pub(crate) fn terminal_writer(&self, conn: &Conn) -> Actor {
        match conn.peer.and_then(|pid| self.agents.agent_of_peer(pid)) {
            Some(agent) => Actor {
                kind: ActorKind::Agent,
                id: agent,
                parent: None,
            },
            None if conn.actor.kind == ActorKind::Ext => conn.actor.clone(),
            None => Actor::user(),
        }
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "a test gate waits up to 10 s; a lane would hold a permit for that wait"
    )]
    pub(crate) async fn before_prompt_effect(
        &self,
        actor: &Actor,
        method: &str,
    ) -> Result<(), RpcError> {
        if actor.kind != ActorKind::Agent {
            return Ok(());
        }
        let Some(gate) = &self.prompt_effect_gate else {
            return Ok(());
        };
        if std::fs::read_to_string(gate).ok().as_deref() != Some("before") {
            return Ok(());
        }
        std::fs::write(gate.with_extension("arrived"), method).map_err(RpcError::internal)?;
        let gate = gate.clone();
        let released = tokio::task::spawn_blocking(move || {
            crate::observers::wait_for_gate(
                gate.parent()
                    .filter(|dir| !dir.as_os_str().is_empty())
                    .unwrap_or(std::path::Path::new(".")),
                std::time::Duration::from_secs(10),
                || !gate.is_file(),
            )
        })
        .await
        .map_err(RpcError::internal)?
        .map_err(RpcError::internal)?;
        if !released {
            return Err(RpcError::conflict(
                "original prompt effect observer was not released",
            ));
        }
        Ok(())
    }

    pub(crate) async fn guard_terminal_read(
        &self,
        actor: &Actor,
        child_read: bool,
        params: &Value,
    ) -> Result<Option<String>, RpcError> {
        self.guard_terminal(actor, child_read, params, false).await
    }

    pub(crate) async fn guard_terminal(
        &self,
        actor: &Actor,
        child_read: bool,
        params: &Value,
        show: bool,
    ) -> Result<Option<String>, RpcError> {
        if actor.kind != ActorKind::Agent {
            return Ok(None);
        }
        let Some(id) = params["id"].as_str() else {
            return Ok(None);
        };
        match self.terminals.owner(id) {
            Some(owner) if show => Ok(owner),
            Some(owner) => self
                .agents
                .guard_terminal_read(actor, id, owner.as_deref(), child_read)
                .await
                .map(|()| owner),
            None if id.parse::<u64>().is_ok_and(|n| n.to_string() == id) => {
                Err(RpcError::not_found(format!("terminal {id}")))
            }
            None => Ok(None),
        }
    }

    pub(crate) async fn terminal_output(
        &self,
        conn: &mut Conn,
        p: contracts::terminal::OutputSelect,
    ) -> Result<contracts::terminal::OutputStarted, RpcError> {
        let id = &p.id;
        let port = conn
            .output
            .as_ref()
            .ok_or_else(|| RpcError::internal("this call cannot receive Terminal output"))?;
        self.guard_terminal_read(&conn.actor, false, &serde_json::json!({ "id": id }))
            .await?;
        if p.view {
            let handle = port.show(id, self.terminals.subscribe_view(id, p.line)?, p.binary);
            return Ok(contracts::terminal::OutputStarted { offset: 0, handle });
        }
        let stream = self.terminals.subscribe_output(id)?;
        let offset = stream.start();
        let handle = port.select(id, stream, p.binary);
        Ok(contracts::terminal::OutputStarted { offset, handle })
    }

    pub(crate) async fn terminal_scroll(
        &self,
        conn: &mut Conn,
        p: contracts::terminal::ViewScroll,
    ) -> Result<(), RpcError> {
        let port = conn
            .output
            .as_ref()
            .ok_or_else(|| RpcError::internal("this call cannot receive Terminal output"))?;
        self.guard_terminal_read(&conn.actor, false, &serde_json::json!({ "id": p.id }))
            .await?;
        port.scroll(&p.id, p.line)
    }

    pub(crate) async fn terminal_text(
        &self,
        conn: &mut Conn,
        p: contracts::terminal::TextParams,
    ) -> Result<contracts::terminal::TextRead, RpcError> {
        self.guard_terminal_read(&conn.actor, false, &serde_json::json!({ "id": p.id }))
            .await?;
        let text = self.terminals.text(&p.id, p.from, p.to)?;
        Ok(contracts::terminal::TextRead { text })
    }

    pub(crate) async fn terminal_turns(
        &self,
        conn: &mut Conn,
        p: contracts::terminal::TerminalId,
    ) -> Result<Vec<contracts::terminal::Turn>, RpcError> {
        self.guard_terminal_read(&conn.actor, false, &serde_json::json!(p))
            .await?;
        self.terminals.turns(&p.id)
    }

    pub(crate) async fn guard_terminal_open(
        &self,
        actor: &Actor,
        params: &Value,
    ) -> Result<(), RpcError> {
        let params: contracts::terminal::OpenParams = rpc::params(params.clone())?;
        match params.workstream.as_deref() {
            Some(workstream) if actor.kind == ActorKind::Agent => {
                self.agents
                    .guard_terminal_read(actor, workstream, Some(workstream), false)
                    .await
            }
            None if !matches!(actor.kind, ActorKind::User | ActorKind::Agent) => Err(
                RpcError::forbidden("only the user or an Agent may open a Project-owned Terminal"),
            ),
            _ => Ok(()),
        }
    }

    pub(crate) async fn home_in_workstream(
        &self,
        pad: bool,
        actor: &Actor,
        created: Value,
    ) -> Result<Value, RpcError> {
        let nodes = self.rail().await?;
        let Some(door) = RailIndex::new(&nodes).workstream_of(&actor.id) else {
            return Ok(created);
        };
        let ctx = self.ctx(Actor::daemon());
        let home = Some(door.id.clone());
        if pad {
            let name = created
                .field("name")
                .as_str()
                .ok_or_else(|| RpcError::internal("a created Pad has no name"))?;
            return rpc::reply(&self.pads.set_home(&ctx, name, home).await?);
        }
        let id = created
            .field("id")
            .as_u64()
            .and_then(|id| u32::try_from(id).ok())
            .ok_or_else(|| RpcError::internal("a created Todo has no id"))?;
        rpc::reply(&self.todos.set_home(&ctx, id, home).await?)
    }

    pub(crate) async fn deliver_pick(
        &self,
        conn: &Conn,
        params: &Value,
        picked: Value,
    ) -> Result<Value, RpcError> {
        let mut picked: contracts::pad::PadPicked = rpc::params(picked)?;
        let sent: contracts::pad::PadPickParams = rpc::params(params.clone())?;
        let block = pads::pick::blocks(&picked.pad.text)
            .into_iter()
            .find(|block| block.name == sent.block);
        let wanted = block
            .as_ref()
            .and_then(|block| {
                block
                    .text
                    .lines()
                    .find_map(|line| line.trim().strip_prefix("agent:"))
            })
            .map(|name| name.trim().to_lowercase());
        let nodes = self.rail().await?;
        let doors: Vec<&contracts::agent::RailNode> = nodes
            .iter()
            .filter(|node| {
                matches!(
                    node.kind(),
                    contracts::agent::NodeKind::Workstream | contracts::agent::NodeKind::Agent
                )
            })
            .collect();
        let named: Vec<_> = doors
            .iter()
            .filter(|node| wanted.as_deref() == Some(node.name.trim().to_lowercase().as_str()))
            .collect();
        let mut targets: Vec<&contracts::agent::RailNode> = Vec::new();
        if let [only] = named.as_slice() {
            targets.push(**only);
        }
        if let Some(home) = picked
            .pad
            .home
            .as_deref()
            .and_then(|home| doors.iter().find(|node| node.id == home))
            && !targets.iter().any(|node| node.id == home.id)
        {
            targets.push(*home);
        }
        for door in targets {
            if sent
                .only
                .as_ref()
                .is_some_and(|only| !only.contains(&door.id))
            {
                continue;
            }
            let error = self
                .reader()
                .call::<contracts::message::Message>(
                    "message",
                    "message.send",
                    serde_json::json!({"to": door.id, "kind": "note", "body": sent.body}),
                    conn.actor.clone(),
                )
                .await
                .err()
                .map(|err| err.message);
            picked.doors.push(contracts::pad::PadPickDelivery {
                id: door.id.clone(),
                name: door.name.clone(),
                error,
            });
        }
        rpc::reply(&picked)
    }

    pub(crate) async fn require_door(&self, actor: &Actor) -> Result<(), RpcError> {
        let is_door = actor.kind == ActorKind::Agent && self.agents.is_door(&actor.id).await;
        if is_door {
            return Ok(());
        }
        Err(RpcError::forbidden(format!(
            "{} is not a Door, so it may not use the GitHub tools",
            actor.id
        )))
    }

    pub(crate) async fn board_home_of(
        &self,
        actor: &Actor,
        mut params: Value,
    ) -> Result<Value, RpcError> {
        if params.get("home").is_some_and(|home| !home.is_null()) {
            return Ok(params);
        }
        let nodes = self.rail().await?;
        if let Some(door) = RailIndex::new(&nodes).workstream_of(&actor.id)
            && let Some(fields) = params.as_object_mut()
        {
            fields.insert("home".into(), Value::String(door.id.clone()));
        }
        Ok(params)
    }

    pub(crate) async fn require_workstream(&self, params: &Value) -> Result<(), RpcError> {
        let home: Option<String> = rpc::params::<HomeOnly>(params.clone())?.home;
        let Some(home) = home else { return Ok(()) };
        let nodes = self.rail().await?;
        match nodes.iter().find(|node| node.id == home) {
            None => Err(RpcError::not_found(format!("rail node {home}"))),
            Some(node) if node.kind() != contracts::agent::NodeKind::Workstream => {
                Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!("rail node {home} is not a Workstream"),
                ))
            }
            Some(_) => Ok(()),
        }
    }

    pub(crate) fn require_user_or_asker(
        &self,
        actor: &Actor,
        params: &Value,
    ) -> Result<(), RpcError> {
        if actor.kind == ActorKind::User {
            return Ok(());
        }
        let id = rpc::params::<contracts::todo::AnswerParams>(params.clone())?.id;
        if actor.kind == ActorKind::Ext && self.todos.asked_by(id, &actor.id) {
            return Ok(());
        }
        Err(RpcError::forbidden(
            "only the user, or the Extension that asked, may answer",
        ))
    }

    pub(crate) async fn require_owner(&self, params: &Value) -> Result<(), RpcError> {
        let Some(owner) = rpc::params::<OwnerOnly>(params.clone())?.owner else {
            return Ok(());
        };
        match owner.kind {
            ActorKind::User if owner == Actor::user() => Ok(()),
            ActorKind::Agent => {
                let nodes = self.rail().await?;
                if nodes.iter().any(|node| {
                    node.id == owner.id
                        && (node.kind() == contracts::agent::NodeKind::Agent
                            || (node.kind() == contracts::agent::NodeKind::Workstream
                                && node.attempt().is_some()))
                }) {
                    Ok(())
                } else {
                    Err(RpcError::not_found(format!("agent {}", owner.id)))
                }
            }
            ActorKind::Ext if self.extensions.may_own_todos(&owner.id) => Ok(()),
            ActorKind::Ext => Err(RpcError::new(
                code::INVALID_PARAMS,
                self.extensions.owner_refusal(&owner.id),
            )),
            _ => Err(RpcError::new(
                code::INVALID_PARAMS,
                "an owner is the user, an Agent or an Extension granted todos.own",
            )),
        }
    }
}
