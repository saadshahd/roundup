//! `rup mcp <agent-id>`: Todos, Pads and Messages as MCP tools for one Agent, over stdio.
//! Every call reaches the Daemon on its own connection identified as that Agent, so it is a Touch by that Agent.

use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Duration;

use crate::machine;
use contracts::bubble_rule;
use contracts::{Actor, ActorKind, agent, terminal, workstream};
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock,
    Implementation, JsonObject, ListToolsResult, PaginatedRequestParams, ServerCapabilities,
    ServerConfig, Tool,
};
use rmcp::service::{RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, ServiceExt};
use rpc::RpcError;
use schemars::JsonSchema;
use serde_json::Value;

/// A Todo or Pad call is a few SQLite statements; past this the Daemon is wedged, and a hung tool call would hang the Agent's turn.
pub(crate) const CALL_TIMEOUT: Duration = Duration::from_secs(10);

/// `ttlMs` and `cacheScope` are required by the client's `tools/list` schema (M4). The tool set is fixed for
/// the life of this process, so the reply is `public` and fresh for an hour.
#[macro_use]
mod agent_tools;
use agent_tools::{
    agent_check_report, agent_context, agent_digest, agent_extras, agent_extras_add,
    agent_set_order, agent_set_visibility, agent_spawn, agent_wake, message_report, todo_list,
    workstream_clear_finished, workstream_rewind,
};

const TOOLS_TTL_MS: u64 = 3_600_000;

/// What a tool's input is, and how the shim fills it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Input {
    /// The tool takes no input and the params are null.
    None,
    /// E4: the params are `{id}` with the shim's own Agent id, and the tool takes no input.
    OwnId,
    /// The params are the tool's arguments.
    Arguments,
    /// The params are the tool's arguments and `id`, the shim's own Agent id, which the tool's schema lacks.
    ArgumentsWithOwnId,
    /// X16: the params carry `reader`, the shim's own Agent id, and the tool's schema lacks it.
    ArgumentsWithOwnReader,
}

/// Who is offered a tool.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Audience {
    Agent,
    /// B20, A32, M10: only a Door is offered it.
    DoorOnly,
}

/// How a call to a tool ends.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    /// One answer within `CALL_TIMEOUT`.
    Answer,
    /// H14: the call waits for the user, so no `CALL_TIMEOUT` applies and its result is the answer's text.
    WaitsForUser,
    /// I9: the call answers once and then pushes Events, so `rup` has it as a command and `rup mcp` does not offer it.
    Stream,
}

/// One entry of the one tool list: `rup mcp` offers it as a tool and `rup` as a command (I1).
pub(crate) struct Offered {
    pub(crate) method: &'static str,
    pub(crate) tool: Tool,
    input: Input,
    pub(crate) audience: Audience,
    pub(crate) delivery: Delivery,
}

impl Offered {
    /// The params of a call by Agent `agent` with the tool's `arguments`.
    pub(crate) fn params(&self, agent: &str, arguments: Option<JsonObject>) -> Value {
        let own = |key: &str, mut arguments: JsonObject| {
            arguments.insert(key.into(), agent.into());
            Value::Object(arguments)
        };
        match self.input {
            Input::None => Value::Null,
            Input::OwnId => serde_json::json!({ "id": agent }),
            Input::Arguments => {
                let mut arguments = arguments.unwrap_or_default();
                if matches!(self.method, "pad.delete" | "todo.delete") {
                    with_key(&mut arguments);
                }
                if self.method == "todo.list" {
                    for (key, default) in
                        [("done", Value::Bool(false)), ("limit", LIST_LIMIT.into())]
                    {
                        if arguments.get(key).is_none_or(Value::is_null) {
                            arguments.insert(key.into(), default);
                        }
                    }
                }
                Value::Object(arguments)
            }
            Input::ArgumentsWithOwnId => own("id", arguments.unwrap_or_default()),
            Input::ArgumentsWithOwnReader => match arguments {
                Some(arguments) => own("reader", arguments),
                None => Value::Object(JsonObject::new()),
            },
        }
    }
}

const LIST_LIMIT: u32 = 50;

pub(crate) fn request_params(method: &str, params: &Value) -> Result<Value, RpcError> {
    if method != "todo.list" {
        return Ok(params.clone());
    }
    let mut sent = params.clone();
    if let Some(object) = sent.as_object_mut()
        && let Some(limit) = object.remove("limit")
        && !limit
            .as_u64()
            .is_some_and(|limit| (1..=500).contains(&limit))
    {
        return Err(RpcError::new(
            rpc::code::INVALID_PARAMS,
            "limit is 1 to 500",
        ));
    }
    Ok(sent)
}

fn todo_page(params: &Value, rows: Value) -> Value {
    let rows = match rows {
        Value::Array(rows) => rows,
        other => return other,
    };
    let limit = params["limit"]
        .as_u64()
        .map_or(LIST_LIMIT as usize, |l| l as usize);
    let total = rows.len();
    let truncated = total > limit;
    let mut page = serde_json::json!({
        "todos": rows.into_iter().take(limit).collect::<Vec<_>>(),
        "total": total,
        "truncated": truncated,
    });
    if truncated {
        page["note"] = format!(
            "{total} Todos match and {limit} are shown; narrow with `owner`, `done` or `limit` (up to 500) instead of calling again"
        )
        .into();
    }
    page
}

/// The Daemon cannot be spoken to; the call fails with a tool error and the next call connects afresh (M5179).
#[derive(Debug)]
enum Gone {
    /// Nothing was sent; the second field is the next step's line, when the cause is known.
    Unreachable(String, Option<&'static str>),
    /// MC22: on a machine with no bridge up.
    Away,
}

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Gone::Unreachable(why, _) => f.write_str(why),
            Gone::Away => f.write_str(machine::AWAY),
        }
    }
}

/// P9a, T6a: a deletion's retry key is the caller's; one the caller gave none is made here, so a
/// replay after an unknown reply is possible. The Daemon makes none.
fn with_key(arguments: &mut JsonObject) {
    if arguments.get("operation").is_none_or(Value::is_null) {
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_err() {
            // Without getrandom, the standard library's per-process random hasher seeds a key.
            use std::hash::{BuildHasher, Hasher};
            let state = std::collections::hash_map::RandomState::new();
            for (at, half) in bytes.chunks_mut(8).enumerate() {
                let mut hasher = state.build_hasher();
                hasher.write_usize(at);
                half.copy_from_slice(&hasher.finish().to_le_bytes());
            }
        }
        let key: String = bytes.iter().map(|b| format!("{b:02x}")).collect();
        arguments.insert("operation".into(), key.into());
    }
}

/// The JSON Schema of `P`, which a params struct makes an object.
fn schema_of<P: JsonSchema>() -> JsonObject {
    schemars::schema_for!(P).ensure_object().clone()
}

/// M9570: the tool with its description ending in the schema's property names, for a client that lists no schemas.
fn with_arguments(tool: &Tool) -> Tool {
    let mut tool = tool.clone();
    let Some(properties) = tool
        .input_schema
        .get("properties")
        .and_then(Value::as_object)
    else {
        return tool;
    };
    if properties.is_empty() {
        return tool;
    }
    let required: Vec<&str> = tool
        .input_schema
        .get("required")
        .and_then(Value::as_array)
        .map(|names| names.iter().filter_map(Value::as_str).collect())
        .unwrap_or_default();
    let names: Vec<String> = properties
        .keys()
        .map(|name| {
            let mark = if required.contains(&name.as_str()) {
                ""
            } else {
                "?"
            };
            format!("{name}{mark}")
        })
        .collect();
    let description = tool.description.as_deref().unwrap_or_default();
    tool.description = Some(format!("{description} Arguments: {}", names.join(", ")).into());
    tool
}

fn offered<P: JsonSchema>(method: &'static str, description: &'static str) -> Offered {
    offer(method, description, schema_of::<P>(), Input::Arguments)
}

fn offered_without_params(method: &'static str, description: &'static str) -> Offered {
    let schema = JsonObject::from_iter([("type".into(), "object".into())]);
    offer(method, description, schema, Input::None)
}

/// The tool for a method: its name with `.` as `_`. The `github.` methods read `github_pr_get`
/// (their camelCase parts split on `_`), the names B5168e lists.
fn tool_name(method: &str) -> String {
    let mut name = String::new();
    for ch in method.replace('.', "_").chars() {
        if ch.is_ascii_uppercase() && method.starts_with("github.") {
            name.push('_');
            name.push(ch.to_ascii_lowercase());
        } else {
            name.push(ch);
        }
    }
    name
}

fn offer(
    method: &'static str,
    description: &'static str,
    schema: JsonObject,
    input: Input,
) -> Offered {
    Offered {
        method,
        tool: Tool::new(
            tool_name(method),
            format!(
                "{description} Agent references accept `me` (you), an exact case-sensitive Rail name, `name:<Rail name>` for collisions, or a canonical id. Owner fields also accept explicit Actors; omitted/null Todo owners remain Unassigned."
            ),
            schema,
        ),
        input,
        audience: Audience::Agent,
        delivery: if matches!(
            method,
            "project.open" | "project.start" | "project.todoUpdate" | "project.todoAssign"
        ) {
            Delivery::WaitsForUser
        } else {
            Delivery::Answer
        },
    }
}

/// M16: the tools a Door is not offered, since each starts a Terminal.
pub(crate) const DOOR_WITHOUT: [&str; 3] = ["agent_run", "terminal_spawn", "terminal_open"];

/// M16: what `rup mcp` offers a Door: the Door-only tools, and no tool that starts a Terminal.
/// Leaving a name out of the list is also its enforcement: a call to it is an unknown tool, and reaches no Daemon.
pub(crate) fn door_tools() -> Vec<Offered> {
    let mut list = tools(true);
    list.retain(|offer| !DOOR_WITHOUT.contains(&&*offer.tool.name));
    list
}

/// B53: a Door asks the App to show a Terminal in its Reach; nothing is read and nothing starts.
fn terminal_show() -> Offered {
    Offered {
        ..offered::<terminal::TerminalId>(
            "terminal.show",
            "Show a Terminal in your Reach to the user, who sees its owner selected. Use it when the user asks to see a child's output; it reads nothing and returns nothing.",
        )
    }
}

/// X11: `agent.run` takes `{id, command, cwd?}`; the shim fills `id`, so a Run is always the caller's own.
fn agent_run() -> Offered {
    with_own_id::<agent::RunParams>(
        "agent.run",
        "agent_run",
        concat!(
            "Run a command in a Terminal of your own that the user can watch, in your Worktree or in `cwd`. Returns the Terminal's id.",
            bubble_rule!()
        ),
    )
}

/// X16: `terminal.read` returns what is new since the caller's last read; the shim fills `reader`.
fn terminal_read() -> Offered {
    let mut schema = schema_of::<terminal::ReadParams>();
    if let Some(Value::Object(properties)) = schema.get_mut("properties") {
        properties.remove("reader");
    }
    Offered {
        tool: Tool::new(
            "terminal_read",
            "Read a Terminal's output you have not read yet, as plain text; `next` is the offset after it. At most 200 lines and 16 384 bytes a call, `truncated` says more remains. With `after`, read from that offset instead and keep your place.",
            schema,
        ),
        ..offer(
            "terminal.read",
            "",
            JsonObject::new(),
            Input::ArgumentsWithOwnReader,
        )
    }
}

/// A tool for `method` whose params carry the caller's own `id`, which the shim fills: the tool's schema lacks it.
fn with_own_id<P: JsonSchema>(
    method: &'static str,
    name: &'static str,
    description: &'static str,
) -> Offered {
    let mut schema = schema_of::<P>();
    if let Some(Value::Object(properties)) = schema.get_mut("properties") {
        properties.remove("id");
    }
    if let Some(Value::Array(required)) = schema.get_mut("required") {
        required.retain(|name| name != "id");
    }
    Offered {
        tool: Tool::new(name, description, schema),
        ..offer(method, "", JsonObject::new(), Input::ArgumentsWithOwnId)
    }
}

/// I9: `events.subscribe`, the one stream of the list.
fn events_stream() -> Offered {
    Offered {
        delivery: Delivery::Stream,
        ..offered::<contracts::SubscribeParams>(
            "events.subscribe",
            "Print the Events saved after a number, one JSON object per line, then stop at the end of the log. `--follow` keeps streaming new ones; `--kept` starts at the oldest kept Event, otherwise without `--after` it starts at the end.",
        )
    }
}

/// I1: the one list both `rup mcp` and `rup` read: M5's tools, and the Door-only ones (marked) when `door`.
/// The streams are in `commands`, not here: an MCP call returns once (I9).
pub(crate) fn tools(door: bool) -> Vec<Offered> {
    commands(door)
        .into_iter()
        .filter(|offer| offer.delivery != Delivery::Stream)
        .collect()
}

/// I1, I9: every entry of the one list, the streams included.
pub(crate) fn commands(door: bool) -> Vec<Offered> {
    let mut list = offered_tools();
    list.retain(|offer| door || offer.audience == Audience::Agent);
    list
}

/// M5: one tool for each method of its first list; the methods left out are in its second, with their reasons (`scenarios/mcp.md`).
macro_rules! push_tool {
    ($list:ident, $wire:literal, none($reason:expr)) => {};
    ($list:ident, $wire:literal, all($($tool:tt)*)) => { push_tool!(@offer $list, $wire, Audience::Agent, $($tool)*); };
    ($list:ident, $wire:literal, door($($tool:tt)*)) => { push_tool!(@offer $list, $wire, Audience::DoorOnly, $($tool)*); };
    (@offer $list:ident, $wire:literal, $door:expr, schema($schema:ty, $description:expr)) => {
        $list.push(Offered { audience: $door, ..offered::<$schema>($wire, $description) });
    };
    (@offer $list:ident, $wire:literal, $door:expr, empty($description:expr)) => {
        $list.push(Offered { audience: $door, ..offered_without_params($wire, $description) });
    };
    (@offer $list:ident, $wire:literal, $door:expr, custom($offer:expr)) => {
        $list.push(Offered { audience: $door, ..$offer });
    };
}
macro_rules! declared_tools {
    ([] $($wire:literal: $params:ty => $result:ty, $handler:ident, $role:ident($($tool:tt)*);)*) => {{
        let mut list = Vec::new();
        $(push_tool!(list, $wire, $role($($tool)*));)*
        list
    }};
}
fn offered_tools() -> Vec<Offered> {
    contracts::all_methods!(declared_tools)
}

/// `value`'s member `key`, or null when `value` has none.
fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

/// Sets member `key` of `value`, which is an object, or null and so becomes one.
fn set_key(value: &mut Value, key: &str, to: Value) {
    if value.is_null() {
        *value = Value::Object(JsonObject::new());
    }
    if let Some(object) = value.as_object_mut() {
        object.insert(key.into(), to);
    }
}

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

async fn rail_nodes(client: &rpc::Client) -> Result<Vec<agent::RailNode>, RpcError> {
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

/// M17: only declared unit replies become acknowledgements; nullable data stays JSON.
pub(crate) fn success_text(method: &str, params: &Value, result: Value) -> String {
    let unit = contracts::methods::METHODS
        .iter()
        .any(|m| m.name == method && m.result == "null");
    if method == "todo.list" {
        return todo_page(params, result).to_string();
    }
    if method == "project.open" {
        return format!(
            "opened Project {}",
            field(&result, "path").as_str().unwrap_or_default()
        );
    }
    if !unit {
        return result.to_string();
    }
    let field = |key: &str| match &params[key] {
        Value::String(text) => text.clone(),
        value => value.to_string(),
    };
    let id = field("id");
    match method {
        "deliverable.remove" => format!("removed publication {id}"),
        "pad.export" => format!("exported Pad {} to {}", field("name"), field("path")),
        "pad.setStorage" => format!(
            "{} Pad files",
            if params["files"] == true {
                "enabled"
            } else {
                "disabled"
            }
        ),
        "agent.discard" => format!("discarded Worktree of Agent {id}"),
        "rail.move" => format!(
            "moved {id} to {}",
            if params["parent"].is_null() {
                "Project root".into()
            } else {
                field("parent")
            }
        ),
        "project.setWorktrees" => format!(
            "{} Worktrees",
            match params["on"].as_bool() {
                Some(true) => "enabled",
                Some(false) => "disabled",
                None => "set the check of",
            }
        ),
        "project.rename" => format!("requested renaming Project to {}", field("name")),
        "terminal.show" => format!("showing Terminal {id}"),
        _ => format!("accepted {}", method.replace('.', " ")),
    }
}

/// B20: whether Agent `id` is a Door, a Workstream's Door, which the Rail shows as a Workstream node with its own id.
pub(crate) async fn is_door(client: &rpc::Client, id: &str) -> Result<bool, String> {
    let tree = client.request("rail.tree", Value::Null);
    match tokio::time::timeout(CALL_TIMEOUT, tree).await {
        Ok(Ok(tree)) => Ok(
            serde_json::from_value::<Vec<agent::RailNode>>(tree).is_ok_and(|nodes| {
                nodes
                    .iter()
                    .any(|node| node.id == id && node.kind() == agent::NodeKind::Workstream)
            }),
        ),
        Ok(Err(err)) => Err(format!("the Daemon would not show the Rail: {err}")),
        Err(_) => Err(format!(
            "no answer to the Rail within {}s",
            CALL_TIMEOUT.as_secs()
        )),
    }
}

struct Shim {
    socket: PathBuf,
    actor: Actor,
    tools: Vec<Offered>,
    channel: Option<std::sync::Arc<Channel>>,
}

/// The start connection, kept open until the first `tools/list` has been answered (A26c).
struct Channel {
    id: String,
    start: rpc::Client,
    reported: tokio::sync::OnceCell<()>,
    listed: std::sync::atomic::AtomicBool,
}

impl Channel {
    /// E6, A26c: tell the Daemon this Agent's `rup mcp` is up, once, on the start connection (after its
    /// `daemon.identify`), after the first `tools/list` and before any tool call. A refusal or silence is
    /// one line on stderr: the tools still work, and the Daemon's Channel says `missing` on its own.
    async fn report(&self) {
        self.reported
            .get_or_init(|| async {
                let up = self.start.request(
                    "agent.channelUp",
                    contracts::agent::NodeId {
                        id: self.id.clone(),
                    },
                );
                match tokio::time::timeout(CALL_TIMEOUT, up).await {
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) => {
                        eprintln!("rup: the Daemon did not take the Channel report: {err}");
                    }
                    Err(_) => eprintln!(
                        "rup: no answer to the Channel report within {}s",
                        CALL_TIMEOUT.as_secs()
                    ),
                }
            })
            .await;
    }
}

impl Shim {
    async fn connect(&self) -> Result<rpc::Client, Gone> {
        if machine::active() {
            return machine::live_client(&self.actor).await.ok_or(Gone::Away);
        }
        let socket = self.socket.display();
        let handshake = async {
            let client = rpc::Client::connect(&self.socket).await.map_err(|err| {
                let cause = if self.socket.exists() {
                    "Daemon not answering"
                } else {
                    "socket file missing"
                };
                Gone::Unreachable(format!("no Daemon at {socket}: {err}"), Some(cause))
            })?;
            crate::machine::identify(&client, &self.actor)
                .await
                .map_err(|err| {
                    Gone::Unreachable(
                        format!("the Daemon at {socket} refused identify: {err}"),
                        None,
                    )
                })?;
            Ok(client)
        };
        tokio::time::timeout(CALL_TIMEOUT, handshake)
            .await
            .map_err(|_| {
                Gone::Unreachable(
                    format!(
                        "no answer from the Daemon at {socket} within {}s",
                        CALL_TIMEOUT.as_secs()
                    ),
                    None,
                )
            })?
    }

    /// B20: whether this Agent is a Door. A Daemon that cannot say leaves the tool out, and says so.
    async fn is_door(&self, start: &rpc::Client) -> bool {
        match is_door(start, &self.actor.id).await {
            Ok(door) => door,
            Err(why) => {
                eprintln!("rup: {why}, so no digest tool");
                false
            }
        }
    }

    async fn call(
        &self,
        offer: &Offered,
        arguments: Option<JsonObject>,
    ) -> Result<Result<String, RpcError>, Gone> {
        let params = offer.params(&self.actor.id, arguments);
        if machine::active() && machine::WAITS.contains(&&*offer.tool.name) {
            // MC22: the call waits in the Spool and the Agent gets its id at once.
            return Ok(
                match machine::spool(&self.actor.id, offer.method, |_| {
                    agents::claude_code::cut::params(params.clone())
                }) {
                    Ok(id) => Ok(serde_json::json!({ "queued": true, "id": id }).to_string()),
                    Err(err) => Err(RpcError::internal(format!("cannot spool the call: {err}"))),
                },
            );
        }
        let client = self.connect().await?;
        if offer.delivery == Delivery::WaitsForUser {
            return Ok(client
                .request(offer.method, &params)
                .await
                .map(|result| success_text(offer.method, &params, result)));
        }
        let display = match display_params(&client, offer.method, &params).await {
            Ok(display) => display,
            Err(error) => return Ok(Err(error)),
        };
        // M5159a: a silent Daemon fails this call alone; the shim stays up for the next one.
        let sent = match request_params(offer.method, &params) {
            Ok(sent) => sent,
            Err(error) => return Ok(Err(error)),
        };
        let Ok(result) =
            tokio::time::timeout(CALL_TIMEOUT, client.request(offer.method, &sent)).await
        else {
            let busy = std::fs::read_to_string(self.socket.with_file_name("hot-cpu"))
                .ok()
                .map(|percent| format!(" (it is at {}% CPU)", percent.trim()))
                .unwrap_or_default();
            let advice = if offer.method == "agent.prompt" {
                "; the prompt may be queued, so read message_list before resending"
            } else {
                ""
            };
            return Ok(Err(RpcError::unknown_outcome(format!(
                "{} got no answer from the Daemon within {} s; the Daemon is busy and was not heard from{busy}{advice}; the work may still finish",
                offer.tool.name,
                CALL_TIMEOUT.as_secs()
            ))));
        };
        let result = match result {
            Ok(result) => display_data(&client, offer.method, result).await,
            Err(error) => Err(error),
        };
        Ok(result.map(|result| success_text(offer.method, &display, result)))
    }
}

impl ServerHandler for Shim {
    // Negotiate the SDK's supported 2025 revision rather than advertising a newer era it
    // does not implement.
    fn supported_protocol_versions(
        &self,
    ) -> std::borrow::Cow<'static, [rmcp::model::ProtocolVersion]> {
        std::borrow::Cow::Borrowed(rmcp::model::ProtocolVersion::known_up_to(
            &rmcp::model::ProtocolVersion::V_2025_11_25,
        ))
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(ServerCapabilities::builder().enable_tools().build())
            .with_server_info(Implementation::new("roundup", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        if let Some(channel) = &self.channel
            && !channel
                .listed
                .swap(true, std::sync::atomic::Ordering::SeqCst)
        {
            // Spawned, so the reply below is written while the report goes out.
            let channel = channel.clone();
            tokio::spawn(async move { channel.report().await });
        }
        // Every tool is always in the one page handed out with no cursor; a cursor asks for
        // whatever comes after that page, which is nothing.
        let tools = match request.and_then(|r| r.cursor) {
            Some(_) => Vec::new(),
            None => self
                .tools
                .iter()
                .map(|offer| with_arguments(&offer.tool))
                .collect(),
        };
        Ok(ListToolsResult::with_all_items(tools)
            .with_ttl_ms(TOOLS_TTL_MS)
            .with_cache_scope(CacheScope::Public))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if let Some(channel) = &self.channel
            && channel.listed.load(std::sync::atomic::Ordering::SeqCst)
        {
            channel.report().await;
        }
        if matches!(request.name.as_ref(), "ask_send" | "ask_list" | "ask_pick") {
            return Err(ErrorData::new(
                rmcp::model::ErrorCode(
                    i32::try_from(rpc::code::FORBIDDEN)
                        .map_err(|e| ErrorData::internal_error(e.to_string(), None))?,
                ),
                format!("{} is user-only", request.name),
                None,
            ));
        }
        let offer = self
            .tools
            .iter()
            .find(|offer| offer.tool.name == request.name)
            .ok_or_else(|| {
                ErrorData::invalid_params(format!("no tool named {}", request.name), None)
            })?;
        let result = self.call(offer, request.arguments).await;
        match result {
            Ok(Ok(result)) => Ok(CallToolResult::success(vec![ContentBlock::text(result)]).into()),
            Ok(Err(err)) => {
                let mut body = serde_json::to_string(&err)
                    .map_err(|e| ErrorData::internal_error(e.to_string(), None))?;
                // M5179: the request went out and no answer came.
                if err.code == rpc::code::UNKNOWN_OUTCOME {
                    body = format!("{}: {body}; the call may have been applied", request.name);
                }
                Ok(CallToolResult::error(vec![ContentBlock::text(body)]).into())
            }
            Err(gone) => {
                // MC22: the away answer is exactly `{"error":"away"}`.
                let body = match gone {
                    Gone::Unreachable(_, cause) => {
                        let line = cause.map_or(String::new(), |cause| format!("\n{cause}"));
                        format!("{}: {gone}; the call was not sent{line}", request.name)
                    }
                    Gone::Away => gone.to_string(),
                };
                Ok(CallToolResult::error(vec![ContentBlock::text(body)]).into())
            }
        }
    }
}

pub async fn run(actor: Actor) -> ExitCode {
    match serve(actor).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(why) => {
            eprintln!("rup: {why}");
            // Returning would block in runtime shutdown on the pending stdin read until the client closes the pipe.
            std::process::exit(1)
        }
    }
}

async fn serve(actor: Actor) -> Result<(), String> {
    let socket = rpc::socket_path().map_err(|err| err.to_string())?;
    let mut shim = Shim {
        socket,
        actor,
        tools: tools(false),
        channel: None,
    };
    if machine::active() {
        // MC22: the Mac may be away at start; the Channel report waits and only the machine's tools are offered.
        // The Door's `agent_digest` is on the list: a machine cannot ask whether its Agent is a Door.
        shim.tools = tools(true);
        shim.tools.retain(|offer| machine::offers(&offer.tool.name));
        let id = shim.actor.id.clone();
        if shim.actor.kind == ActorKind::Agent {
            let _ = machine::spool(&id, "agent.channelUp", |_| serde_json::json!({ "id": id }));
        }
        return shim.run().await;
    }
    let start = shim.connect().await.map_err(|gone| gone.to_string())?;
    let meta = shim.is_door(&start).await;
    if meta {
        shim.tools = door_tools();
    }
    if let Ok(guide) = std::env::var("ROUNDUP_NAMING_GUIDE") {
        for offer in &mut shim.tools {
            if offer.method == "pad.create" {
                let description = offer.tool.description.as_deref().unwrap_or_default();
                offer.tool.description =
                    Some(format!("{description} Naming guide: {guide}").into());
            } else if offer.method == "agent.spawn" {
                let description = offer.tool.description.as_deref().unwrap_or_default();
                offer.tool.description = Some(format!(
                    "{description} Naming guide: {guide} Supply an optional name, trimmed and at most 42 characters; sibling collisions receive a suffix. When name is omitted, the first prompt names the child if Automatic renaming is on, otherwise it keeps its current name."
                ).into());
            }
        }
    }
    // CL2: an Ext Actor has no Channel to report.
    if shim.actor.kind == ActorKind::Agent {
        shim.channel = Some(std::sync::Arc::new(Channel {
            id: shim.actor.id.clone(),
            start,
            reported: tokio::sync::OnceCell::new(),
            listed: std::sync::atomic::AtomicBool::new(false),
        }));
    }
    shim.run().await
}

impl Shim {
    async fn run(self) -> Result<(), String> {
        let running = self
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|err| err.to_string())?;
        running
            .waiting()
            .await
            .map(|_| ())
            .map_err(|err| err.to_string())
    }
}

#[cfg(test)]
mod tests;

#[cfg(test)]
mod c4_policy;
