//! Canonicalize Agent and Workstream inputs before authority checks and effects.
use super::*;
use crate::field::Field;
use crate::route::policy::policy;
use contracts::agent::{NodeKind, RailNode};
use contracts::{Inputs, agent_inputs};

fn is_agent(node: &RailNode) -> bool {
    node.kind() == NodeKind::Agent
        || (node.kind() == NodeKind::Workstream && node.attempt().is_some())
}

fn select(
    nodes: &[RailNode],
    actor: &Actor,
    last_id: i64,
    text: &str,
    kind: NodeKind,
) -> Result<String, RpcError> {
    let (label, accepts): (&str, fn(&RailNode) -> bool) = match kind {
        NodeKind::Group => ("Group", |node| node.kind() == NodeKind::Group),
        NodeKind::Extension => ("Extension", |node| node.kind() == NodeKind::Extension),
        NodeKind::Agent => ("Agent", is_agent),
        NodeKind::Workstream => ("Workstream", |node| node.kind() == NodeKind::Workstream),
    };
    let explicit = text.strip_prefix("name:");
    if explicit.is_none() {
        if text == "me" {
            return if actor.kind == ActorKind::Agent {
                Ok(actor.id.clone())
            } else {
                Err(RpcError::new(
                    code::INVALID_PARAMS,
                    "me requires an authenticated Agent",
                ))
            };
        }
        if actor.kind == ActorKind::Agent && text == actor.id {
            return Ok(actor.id.clone());
        }
        if nodes.iter().any(|n| n.id == text)
            || text
                .parse::<i64>()
                .is_ok_and(|id| id > 0 && id <= last_id && id.to_string() == text)
        {
            return Ok(text.to_owned());
        }
    }
    let name = explicit.unwrap_or(text);
    let mut matches: Vec<_> = nodes
        .iter()
        .filter(|n| accepts(n) && n.name == name)
        .collect();
    if matches.is_empty() && explicit.is_none() {
        matches = nodes
            .iter()
            .filter(|n| {
                let mut rest = n.name.as_str();
                while let Some(tail) = rest.strip_prefix("Continues ") {
                    rest = tail;
                    if accepts(n) && rest == name {
                        return true;
                    }
                }
                false
            })
            .collect();
    }
    match matches.as_slice() {
        [node] => Ok(node.id.clone()),
        [] => {
            let names: Vec<_> = nodes
                .iter()
                .filter(|n| accepts(n))
                .map(|n| n.name.as_str())
                .collect();
            Err(RpcError::not_found(format!(
                "{label} {name:?}; available {label} Rail names: {}",
                if names.is_empty() {
                    "none".into()
                } else {
                    names.join(", ")
                }
            )))
        }
        _ => {
            let candidates: Vec<_> = matches
                .iter()
                .map(|node| {
                    let home = node
                        .ancestors(nodes)
                        .find(|above| above.kind() == NodeKind::Workstream)
                        .map_or("Project root", |door| door.name.as_str());
                    format!("{home}/{} ({})", node.name, node.id)
                })
                .collect();
            Err(RpcError::conflict(format!(
                "ambiguous {label} {name:?}: {}",
                candidates.join(", ")
            )))
        }
    }
}

fn string(
    nodes: &[RailNode],
    actor: &Actor,
    last_id: i64,
    value: &mut Value,
    user: bool,
) -> Result<(), RpcError> {
    if let Some(text) = value.as_str() {
        if user && text == "you" {
            return Ok(());
        }
        *value = Value::String(select(nodes, actor, last_id, text, NodeKind::Agent)?);
    }
    Ok(())
}

fn owner(
    nodes: &[RailNode],
    actor: &Actor,
    last_id: i64,
    value: &mut Value,
) -> Result<(), RpcError> {
    if let Some(text) = value.as_str() {
        let id = select(nodes, actor, last_id, text, NodeKind::Agent)?;
        *value = json!({"kind":"agent", "id":id, "parent":null});
    } else if value["kind"] == "agent" {
        // Explicit Actors retain opaque stored identities, including retired owners.
        if value["id"].as_str().is_some_and(|id| {
            id != "me" && !id.starts_with("name:") && !nodes.iter().any(|n| n.name == id)
        }) {
            return Ok(());
        }
        string(nodes, actor, last_id, &mut value["id"], false)?;
    }
    Ok(())
}

impl Daemon {
    pub(crate) async fn resolve_agent_inputs(
        &self,
        actor: &Actor,
        method: &str,
        mut params: Value,
    ) -> Result<Value, RpcError> {
        policy(method).ok_or_else(|| RpcError::method_not_found(method))?;
        let inputs = agent_inputs(method);
        if inputs == Inputs::StartDoor
            && let Some(id) = params.field("id").as_str()
        {
            let nodes = self.rail().await?;
            let last_id = self.agents.rail_last_id()?;
            let selected = select(&nodes, actor, last_id, id, NodeKind::Workstream)?;
            if let Some(object) = params.as_object_mut() {
                object.insert("id".to_owned(), selected.into());
            }
            return Ok(params);
        }
        if inputs == Inputs::Wake {
            wake::parse_request(params.clone())?;
        }
        // Provenance also filters historical user/Extension Actors and retired Agent identities.
        if inputs == Inputs::Provenance
            && let Some(id) = params.field("actor_id").as_str()
            && id != "me"
            && !id.starts_with("name:")
            && (id == actor.id
                || id == "you"
                || id.starts_with("ext:")
                || !self
                    .touches
                    .touched(id)
                    .map_err(RpcError::internal)?
                    .is_empty())
        {
            return Ok(params);
        }
        // Only declared reference fields are interpreted; ids of other objects and prose are untouched.
        let spawned_by_agent = inputs == Inputs::Spawn && actor.kind == ActorKind::Agent;
        if spawned_by_agent && let Some(parent) = params.get_mut("parent") {
            *parent = json!(actor.id);
        }
        let may_name_non_agent = matches!(
            inputs,
            Inputs::To | Inputs::RouteSet | Inputs::Maker | Inputs::Provenance
        );
        let fields: Vec<(&str, bool)> = match inputs {
            Inputs::Owner | Inputs::Wake | Inputs::Rewind | Inputs::Clear => Vec::new(),
            Inputs::Spawn if spawned_by_agent => Vec::new(),
            Inputs::Reader if !params.field("after").is_null() => Vec::new(),
            _ => inputs
                .params()
                .iter()
                .filter(|&&field| match (inputs, field) {
                    // Reserved sender identities keep their meaning even when an Agent shares the name.
                    (Inputs::RouteSet, "from") => !params
                        .field("from")
                        .as_str()
                        .is_some_and(|from| from == Actor::daemon().id || from.starts_with("ext:")),
                    (Inputs::Provenance, _) => {
                        params.field(field).as_str() != Some(Actor::daemon().id.as_str())
                    }
                    _ => true,
                })
                .map(|&field| (field, may_name_non_agent))
                .collect(),
        };
        let has_owner = inputs == Inputs::Owner;
        let has_list = matches!(inputs, Inputs::Wake | Inputs::Rewind | Inputs::Clear);
        if !has_owner
            && !has_list
            && !fields
                .iter()
                .any(|(field, _)| params.field(field).is_string())
        {
            return Ok(params);
        }
        let last_id = self.agents.rail_last_id()?;
        // RT8881b: a plain Agent id needs no name lookup, so it must not read the whole Rail.
        let by_id = !has_owner
            && !has_list
            && inputs != Inputs::Remove
            && fields.iter().all(|(field, user)| {
                params.field(field).as_str().is_none_or(|text| {
                    (*user && text == "you")
                        || text == "me"
                        || (actor.kind == ActorKind::Agent && text == actor.id)
                        || text
                            .parse::<i64>()
                            .is_ok_and(|id| id > 0 && id <= last_id && id.to_string() == text)
                })
            });
        let nodes = if by_id {
            Vec::new()
        } else {
            self.rail().await?
        };
        // Retained removal receipts keep their authority and key-conflict precedence.
        if inputs == Inputs::Remove
            && let Some(operation) = params.field("operation").as_str()
        {
            if actor.kind == ActorKind::Ext {
                return Err(RpcError::forbidden(
                    "an Extension may not retain a Rail removal",
                ));
            }
            if self.agents.rail_deletion(actor, operation)?.is_some()
                && let Some(id) = params.field("id").as_str()
                && select(&nodes, actor, last_id, id, NodeKind::Agent)
                    .is_err_and(|e| e.code == code::NOT_FOUND)
            {
                return Err(RpcError::conflict("removal key already names another node"));
            }
        }
        if has_owner && let Some(value) = params.get_mut("owner") {
            owner(&nodes, actor, last_id, value)?;
        }
        for (field, user) in fields {
            if let Some(value) = params.get_mut(field) {
                let typed = value.as_str().map(str::to_owned);
                if let Err(error) = string(&nodes, actor, last_id, value, user) {
                    return Err(match typed {
                        Some(text) if method.starts_with("message.") && field == "id" => {
                            self.agent_not_message(&text, error).await
                        }
                        Some(text)
                            if inputs == Inputs::To
                                && field == "to"
                                && error.code == code::NOT_FOUND =>
                        {
                            match self.agents.former_holder(&text) {
                                Some(node) => RpcError::not_found(format!(
                                    "{}; the Agent formerly named {text} is now {} ({})",
                                    error.message.trim_start_matches("not found: "),
                                    node.name,
                                    node.id
                                )),
                                None => error,
                            }
                        }
                        _ => error,
                    });
                }
            }
        }
        let list = if inputs == Inputs::Wake {
            params.get_mut("ids")
        } else {
            None
        };
        if let Some(Value::Array(ids)) = list {
            for id in ids {
                string(&nodes, actor, last_id, id, false)?;
            }
        }
        if inputs == Inputs::Clear
            && let Some(Value::Array(agents)) = params.get_mut("agents")
        {
            let mut resolved: Vec<Value> = Vec::new();
            for mut agent in std::mem::take(agents) {
                let parts = match string(&nodes, actor, last_id, &mut agent, false) {
                    Ok(()) => vec![agent],
                    Err(error) if error.code != code::NOT_FOUND => return Err(error),
                    Err(_) => match agent.as_str() {
                        Some(text) if text.contains(',') => text
                            .split(',')
                            .map(str::trim)
                            .filter(|part| !part.is_empty())
                            .map(|part| Value::String(part.to_owned()))
                            .collect(),
                        _ => vec![agent],
                    },
                };
                for mut part in parts {
                    if let Err(error) = string(&nodes, actor, last_id, &mut part, false)
                        && error.code != code::NOT_FOUND
                    {
                        return Err(error);
                    }
                    if !resolved.contains(&part) {
                        resolved.push(part);
                    }
                }
            }
            *agents = resolved;
        }
        if inputs == Inputs::Rewind
            && let Some(Value::Array(turns)) = params.get_mut("turns")
        {
            for agent in turns.iter_mut().filter_map(|turn| turn.get_mut("agent")) {
                string(&nodes, actor, last_id, agent, false)?;
            }
        }
        Ok(params)
    }
}
