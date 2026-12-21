use super::{CALL_TIMEOUT, field, set_key};
use contracts::agent;
use rpc::RpcError;
use serde_json::Value;

// Resolve before actions: discard removes the node, so a lookup after success loses its name.
// These parameters are for rendering; the request keeps the original machine ids.
pub(crate) async fn display_params(
    client: &rpc::Client,
    method: &str,
    params: &Value,
) -> Result<Value, RpcError> {
    if !matches!(method, "agent.discard" | "rail.move") {
        return Ok(params.clone());
    }
    let nodes = rail_nodes(client).await?;
    let mut display = params.clone();
    set_key(
        &mut display,
        "id",
        rail_name(&nodes, field(params, "id")).into(),
    );
    if method == "rail.move" && !field(params, "parent").is_null() {
        set_key(
            &mut display,
            "parent",
            rail_name(&nodes, field(params, "parent")).into(),
        );
    }
    Ok(display)
}

pub(super) async fn rail_nodes(client: &rpc::Client) -> Result<Vec<agent::RailNode>, RpcError> {
    let result = tokio::time::timeout(CALL_TIMEOUT, client.request("rail.tree", ()))
        .await
        .map_err(|_| {
            RpcError::internal("could not read Rail names: the Daemon did not answer")
        })??;
    serde_json::from_value(result).map_err(RpcError::internal)
}

fn rail_name(nodes: &[agent::RailNode], id: &Value) -> String {
    nodes
        .iter()
        .find(|node| Some(node.id.as_str()) == id.as_str())
        .map_or_else(|| "an Agent that is gone".into(), |node| node.name.clone())
}

pub(crate) async fn display_data(
    client: &rpc::Client,
    method: &str,
    mut result: Value,
) -> Result<Value, RpcError> {
    match method {
        "rail.tree" => {
            let nodes: Vec<agent::RailNode> =
                serde_json::from_value(result.clone()).map_err(RpcError::internal)?;
            for node in result
                .as_array_mut()
                .ok_or_else(|| RpcError::internal("invalid Rail tree"))?
            {
                if !field(node, "parent").is_null() {
                    let name = rail_name(&nodes, field(node, "parent"));
                    set_key(node, "parent_name", name.into());
                }
            }
        }
        // A Door asks the user; only an Agent destination needs a Rail name.
        "agent.context"
            if field(field(&result, "ask"), "to")
                .as_str()
                .is_some_and(|to| to != "you") =>
        {
            let nodes = rail_nodes(client).await?;
            let name = rail_name(&nodes, field(field(&result, "ask"), "to"));
            if let Some(ask) = result.get_mut("ask") {
                set_key(ask, "name", name.into());
            }
        }
        _ => {}
    }
    link_nodes(client, &mut result).await;
    link_pads_and_todos(client, &mut result).await;
    Ok(result)
}

/// AL1: whether `value` holds an object that names something by `id` and `name`.
fn names_something(value: &Value) -> bool {
    match value {
        Value::Object(map) => {
            (map.get("id").is_some_and(Value::is_string)
                && map.get("name").is_some_and(Value::is_string))
                || map.values().any(names_something)
        }
        Value::Array(items) => items.iter().any(names_something),
        _ => false,
    }
}

/// AL1: gives each object of `value` that names a Rail node by `id` and `name` the node's LK1 `link`.
fn add_links(value: &mut Value, key: &str, nodes: &[agent::RailNode]) {
    match value {
        Value::Object(map) => {
            let link = map
                .get("id")
                .and_then(Value::as_str)
                .filter(|_| map.get("name").is_some_and(Value::is_string))
                .and_then(|id| nodes.iter().find(|node| node.id == id))
                .and_then(|node| contracts::link::node_link(key, node));
            for child in map.values_mut() {
                add_links(child, key, nodes);
            }
            if let Some(link) = link {
                map.insert("link".into(), link.into());
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| add_links(item, key, nodes)),
        _ => {}
    }
}

/// AL7: the kind and id of a Pad (`incarnation` and `name`) or a Todo (numeric `id` and `title`).
fn pad_or_todo(map: &serde_json::Map<String, Value>) -> Option<(&'static str, String)> {
    if map.get("incarnation").is_some_and(Value::is_string)
        && let Some(name) = map.get("name").and_then(Value::as_str)
    {
        return Some(("pad", name.to_owned()));
    }
    if map.get("title").is_some_and(Value::is_string)
        && let Some(id) = map.get("id").and_then(Value::as_u64)
    {
        return Some(("todo", id.to_string()));
    }
    None
}

/// AL7: whether `value` holds a Pad or a Todo object.
fn holds_pad_or_todo(value: &Value) -> bool {
    match value {
        Value::Object(map) => pad_or_todo(map).is_some() || map.values().any(holds_pad_or_todo),
        Value::Array(items) => items.iter().any(holds_pad_or_todo),
        _ => false,
    }
}

/// AL7: gives each Pad and Todo object of `value` its LK1 `link`.
fn add_object_links(value: &mut Value, key: &str) {
    match value {
        Value::Object(map) => {
            let link =
                pad_or_todo(map).map(|(kind, id)| contracts::link::object_link(kind, &id, key));
            for child in map.values_mut() {
                add_object_links(child, key);
            }
            if let Some(link) = link {
                map.insert("link".into(), link.into());
            }
        }
        Value::Array(items) => items
            .iter_mut()
            .for_each(|item| add_object_links(item, key)),
        _ => {}
    }
}

/// AL1: a Door's tool reply names an Agent with its link, so the Door can give the user a link to act in it.
/// AL6: the reply already succeeded, so a failed read of the Rail or the Project key leaves it without links.
async fn link_nodes(client: &rpc::Client, result: &mut Value) {
    if !names_something(result) {
        return;
    }
    let Ok(nodes) = rail_nodes(client).await else {
        return;
    };
    if let Some(key) = project_key(client).await {
        add_links(result, &key, &nodes);
    }
}

/// AL7: a Pad or Todo in a reply carries its link; AL6 holds for a failed read of the Project key.
pub(crate) async fn link_pads_and_todos(client: &rpc::Client, result: &mut Value) {
    if !holds_pad_or_todo(result) {
        return;
    }
    if let Some(key) = project_key(client).await {
        add_object_links(result, &key);
    }
}

async fn project_key(client: &rpc::Client) -> Option<String> {
    let ping = tokio::time::timeout(CALL_TIMEOUT, client.request("daemon.ping", Value::Null)).await;
    let Ok(Ok(ping)) = ping else { return None };
    field(&ping, "projectKey").as_str().map(str::to_owned)
}
