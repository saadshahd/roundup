use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use crate::machine;
use backon::{ConstantBuilder, ExponentialBuilder, Retryable};
use contracts::bubble_rule;
use contracts::{Actor, ActorKind, agent, terminal, workstream};
use rmcp::model::{
    CacheScope, CallToolRequestParams, CallToolResponse, CallToolResult, ClientNotification,
    ClientRequest, ContentBlock, Implementation, JsonObject, ListToolsResult,
    PaginatedRequestParams, ServerCapabilities, ServerConfig, ServerResult, Tool,
};
use rmcp::service::{NotificationContext, RequestContext, RoleServer};
use rmcp::{ErrorData, ServerHandler, Service, ServiceExt};
pub(crate) use rpc::CALL_TIMEOUT;

const SPAWN_WORKTREE_CALL_TIMEOUT: Duration = Duration::from_secs(30);
use rpc::RpcError;
use schemars::JsonSchema;
use serde_json::Value;

pub(crate) const RECONNECT_WAIT: Duration = Duration::from_secs(3);
pub(crate) const RESTART_WAIT: Duration = Duration::from_secs(45);
const RECONNECT_STEP: Duration = Duration::from_millis(250);

#[macro_use]
mod agent_tools;
pub(crate) mod display;
pub(crate) mod todo_page;
use agent_tools::{
    agent_check_report, agent_context, agent_digest, agent_extras, agent_extras_add,
    agent_set_order, agent_set_visibility, agent_spawn, agent_wait_end, agent_wake, extension_run,
    message_report, todo_list, workstream_clear_finished,
};

const TOOLS_TTL_MS: u64 = 3_600_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Input {
    None,
    OwnId,
    Arguments,
    ArgumentsWithOwnId,
    ArgumentsWithOwnReader,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Audience {
    Agent,
    DoorOnly,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Delivery {
    Answer,
    WaitsForUser,
    Stream,
}

#[derive(Clone)]
pub(crate) struct Offered {
    pub(crate) method: &'static str,
    pub(crate) tool: Tool,
    input: Input,
    pub(crate) audience: Audience,
    pub(crate) delivery: Delivery,
}

impl Offered {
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
                    for (key, default) in [
                        ("done", Value::Bool(false)),
                        ("limit", todo_page::LIST_LIMIT.into()),
                    ] {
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

#[derive(Debug)]
enum Gone {
    Unreachable(String, Option<&'static str>),
    Denied(String),
    Away,
}

impl std::fmt::Display for Gone {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Gone::Unreachable(why, _) | Gone::Denied(why) => f.write_str(why),
            Gone::Away => f.write_str(machine::AWAY),
        }
    }
}

fn with_key(arguments: &mut JsonObject) {
    if arguments.get("operation").is_none_or(Value::is_null) {
        let mut bytes = [0u8; 16];
        if getrandom::fill(&mut bytes).is_err() {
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

fn schema_of<P: JsonSchema>() -> JsonObject {
    schemars::schema_for!(P).ensure_object().clone()
}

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

fn with_naming(method: &str, tool: &mut Tool) {
    let properties = tool.input_schema.get("properties");
    let takes_owner = tool
        .input_schema
        .get("$defs")
        .is_some_and(|defs| defs.get("Owner").is_some());
    let names_agent = takes_owner
        || contracts::agent_inputs(method)
            .params()
            .iter()
            .filter_map(|name| properties.and_then(|all| all.get(name)))
            .any(|param| param["type"] != "integer");
    let mut description = tool.description.as_deref().unwrap_or_default().to_owned();
    if names_agent {
        description.push_str(" Agent references accept `me` (you), an exact case-sensitive Rail name, `name:<Rail name>` for collisions, or a canonical id.");
    }
    if takes_owner {
        description.push_str(" Owner fields also accept explicit Actors; omitted/null Todo owners remain Unassigned.");
    }
    tool.description = Some(description.into());
}

fn offered<P: JsonSchema>(method: &'static str, description: &'static str) -> Offered {
    offer(method, description, schema_of::<P>(), Input::Arguments)
}

fn offered_without_params(method: &'static str, description: &'static str) -> Offered {
    let schema = JsonObject::from_iter([("type".into(), "object".into())]);
    offer(method, description, schema, Input::None)
}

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
        tool: Tool::new(tool_name(method), description, schema),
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

pub(crate) const DOOR_WITHOUT: [&str; 3] = ["agent_run", "terminal_spawn", "terminal_open"];

pub(crate) fn door_tools() -> Vec<Offered> {
    let mut list = tools(true);
    list.retain(|offer| !DOOR_WITHOUT.contains(&&*offer.tool.name));
    list
}

fn terminal_show() -> Offered {
    Offered {
        ..offered::<terminal::TerminalId>(
            "terminal.show",
            "Show a Terminal in your Reach to the user, who sees its owner selected. Use it when the user asks to see a child's output; it reads nothing and returns nothing.",
        )
    }
}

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

fn events_stream() -> Offered {
    Offered {
        delivery: Delivery::Stream,
        ..offered::<contracts::SubscribeParams>(
            "events.subscribe",
            "Print the Events saved after a number, one JSON object per line, then stop at the end of the log. `--follow` keeps streaming new ones; `--kept` starts at the oldest kept Event, otherwise without `--after` it starts at the end.",
        )
    }
}

pub(crate) fn tools(door: bool) -> Vec<Offered> {
    commands(door)
        .into_iter()
        .filter(|offer| offer.delivery != Delivery::Stream)
        .collect()
}

pub(crate) fn commands(door: bool) -> Vec<Offered> {
    let mut list = offered_tools();
    list.retain(|offer| door || offer.audience == Audience::Agent);
    list
}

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
    let mut list: Vec<Offered> = contracts::all_methods!(declared_tools);
    for offer in &mut list {
        with_naming(offer.method, &mut offer.tool);
        if TERMINAL_ID_METHODS.contains(&offer.method) {
            let mut schema = (*offer.tool.input_schema).clone();
            if let Some(Value::Object(id)) = schema
                .get_mut("properties")
                .and_then(|properties| properties.get_mut("id"))
            {
                id.insert("description".into(), TERMINAL_ID_HELP.into());
            }
            offer.tool.input_schema = std::sync::Arc::new(schema);
        }
    }
    list
}

const TERMINAL_ID_METHODS: [&str; 4] = [
    "terminal.search",
    "terminal.read",
    "terminal.screen",
    "terminal.snapshot",
];

const TERMINAL_ID_HELP: &str = "A Terminal id: the `terminal_id` of the Agent's node in `rail.tree`, not an Agent id, name or reference.";

fn field<'a>(value: &'a Value, key: &str) -> &'a Value {
    value.get(key).unwrap_or(&Value::Null)
}

fn set_key(value: &mut Value, key: &str, to: Value) {
    if value.is_null() {
        *value = Value::Object(JsonObject::new());
    }
    if let Some(object) = value.as_object_mut() {
        object.insert(key.into(), to);
    }
}

pub(crate) fn success_text(method: &str, params: &Value, result: Value) -> String {
    let unit = contracts::methods::METHODS
        .iter()
        .any(|m| m.name == method && m.result == "null");
    if method == "todo.list" {
        return todo_page::page(params, result).to_string();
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
    tools: tokio::sync::OnceCell<Vec<Offered>>,
    reported: tokio::sync::OnceCell<()>,
    listed: AtomicBool,
}

impl Shim {
    async fn connect(&self) -> Result<rpc::Client, Gone> {
        if machine::active() {
            return machine::live_client(&self.actor).await.ok_or(Gone::Away);
        }
        let socket = self.socket.display();
        let handshake = async {
            let client = rpc::Client::connect(&self.socket).await.map_err(|err| {
                if err.kind() == std::io::ErrorKind::PermissionDenied {
                    return Gone::Denied(format!(
                        "no Daemon at {socket}: the sandbox denied the socket ({err})"
                    ));
                }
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

    async fn connect_waiting(&self) -> Result<rpc::Client, Gone> {
        (|| self.connect())
            .retry(
                ConstantBuilder::default()
                    .with_delay(RECONNECT_STEP)
                    .with_max_times(
                        (RESTART_WAIT.as_millis() / RECONNECT_STEP.as_millis()) as usize,
                    ),
            )
            .when(|gone| matches!(gone, Gone::Unreachable(_, _)))
            .await
    }

    async fn known_tools(&self) -> Result<&[Offered], Gone> {
        self.tools
            .get_or_try_init(|| async {
                let client = self.connect().await?;
                let door = is_door(&client, &self.actor.id)
                    .await
                    .map_err(|why| Gone::Unreachable(why, None))?;
                Ok(offers(door))
            })
            .await
            .map(Vec::as_slice)
    }

    async fn offered(&self) -> std::borrow::Cow<'_, [Offered]> {
        match tokio::time::timeout(RECONNECT_WAIT, self.known_tools()).await {
            Ok(Ok(tools)) => tools.into(),
            _ => offers(false).into(),
        }
    }

    async fn report_channel(&self) -> Result<(), Gone> {
        self.known_tools().await?;
        if self.actor.kind != ActorKind::Agent || machine::active() {
            return Ok(());
        }
        self.reported
            .get_or_try_init(|| async {
                let client = self.connect().await?;
                let own = contracts::agent::NodeId {
                    id: self.actor.id.clone(),
                };
                let up = client.request("agent.channelUp", own);
                match tokio::time::timeout(CALL_TIMEOUT, up).await {
                    Ok(Ok(_)) => {}
                    Ok(Err(err)) if err.code == rpc::code::UNKNOWN_OUTCOME => {
                        return Err(Gone::Unreachable(err.to_string(), None));
                    }
                    Ok(Err(err)) => {
                        eprintln!("rup: the Daemon did not take the Channel report: {err}");
                    }
                    Err(_) => {
                        return Err(Gone::Unreachable(
                            "no answer to the Channel report".into(),
                            None,
                        ));
                    }
                }
                Ok(())
            })
            .await
            .copied()
    }

    async fn reach_the_daemon(&self, peer: rmcp::Peer<RoleServer>, offered: bool) {
        let forever = || {
            ExponentialBuilder::default()
                .with_min_delay(RECONNECT_STEP)
                .with_max_delay(RECONNECT_WAIT)
                .without_max_times()
        };
        let known = (|| self.known_tools()).retry(forever()).await;
        let stood_in = offers(false).len();
        if !offered && known.is_ok_and(|tools| tools.len() != stood_in) {
            let _ = peer.notify_tool_list_changed().await;
        }
        let _ = (|| self.report_channel()).retry(forever()).await;
    }

    async fn children_named(
        &self,
        client: &rpc::Client,
        method: &str,
        params: &Value,
    ) -> Option<Vec<String>> {
        if method != "agent.spawn" {
            return None;
        }
        let name = field(params, "name").as_str()?;
        let nodes = display::rail_nodes(client).await.ok()?;
        Some(
            nodes
                .into_iter()
                .filter(|node| {
                    node.base.name == name && node.base.parent.as_deref() == Some(&self.actor.id)
                })
                .map(|node| node.base.id)
                .collect(),
        )
    }

    async fn call(
        &self,
        offer: &Offered,
        arguments: Option<JsonObject>,
    ) -> Result<Result<String, RpcError>, Gone> {
        let params = offer.params(&self.actor.id, arguments.clone());
        if machine::active() && machine::WAITS.contains(&&*offer.tool.name) {
            return Ok(
                match machine::spool(&self.actor.id, offer.method, |_| {
                    agents::claude_code::cut::params(params.clone())
                }) {
                    Ok(id) => Ok(serde_json::json!({ "queued": true, "id": id }).to_string()),
                    Err(err) => Err(RpcError::internal(format!("cannot spool the call: {err}"))),
                },
            );
        }
        let client = match self.connect_waiting().await {
            Ok(client) => client,
            Err(gone) => {
                if matches!(gone, Gone::Unreachable(_, Some(_))) {
                    crate::pending::hold(
                        &self.socket,
                        &self.actor,
                        &offer.tool.name,
                        &serde_json::to_string(&params).unwrap_or_default(),
                    );
                }
                return Err(gone);
            }
        };
        crate::pending::hand_over(&client, &self.socket).await;
        if offer.method == "action.run" {
            return Ok(extension_call(&client, &self.actor.id, arguments).await);
        }
        if offer.delivery == Delivery::WaitsForUser {
            return Ok(client
                .request(offer.method, &params)
                .await
                .map(|result| success_text(offer.method, &params, result)));
        }
        let display = match display::display_params(&client, offer.method, &params).await {
            Ok(display) => display,
            Err(error) => return Ok(Err(error)),
        };
        let known = self.children_named(&client, offer.method, &params).await;
        let sent = match todo_page::request_params(offer.method, &params) {
            Ok(sent) => sent,
            Err(error) => return Ok(Err(error)),
        };
        let bound = call_bound(offer.method, &params);
        let Ok(result) = tokio::time::timeout(bound, client.request(offer.method, &sent)).await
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
            let started = match &known {
                Some(known) => self
                    .children_named(&client, offer.method, &params)
                    .await
                    .and_then(|now| now.into_iter().find(|id| !known.contains(id)))
                    .map(|id| format!("; started: {id}; a retry is not needed"))
                    .unwrap_or_default(),
                None => String::new(),
            };
            return Ok(Err(RpcError::unknown_outcome(format!(
                "{} got no answer from the Daemon within {} s; the Daemon is busy and was not heard from{busy}{advice}; the work may still finish{started}",
                offer.tool.name,
                bound.as_secs()
            ))));
        };
        let result = match result {
            Ok(result) => display::display_data(&client, offer.method, result).await,
            Err(error) => Err(error),
        };
        Ok(result.map(|result| success_text(offer.method, &display, result)))
    }
}

fn call_bound(method: &str, params: &Value) -> Duration {
    let worktree = params.get("worktree").is_some_and(|value| !value.is_null());
    if method == "agent.spawn" && worktree {
        SPAWN_WORKTREE_CALL_TIMEOUT
    } else {
        CALL_TIMEOUT
    }
}

async fn extension_call(
    client: &rpc::Client,
    agent: &str,
    arguments: Option<JsonObject>,
) -> Result<String, RpcError> {
    let arguments = Value::Object(arguments.unwrap_or_default());
    let word = |key: &str| {
        arguments
            .get(key)
            .and_then(Value::as_str)
            .map(str::to_owned)
            .ok_or_else(|| {
                RpcError::new(
                    rpc::code::INVALID_PARAMS,
                    format!("extension_run needs `{key}`, a string"),
                )
            })
    };
    let (extension, command) = (word("extension")?, word("command")?);
    let mut args: Vec<contracts::action::ActionPair> = match arguments.get("args") {
        None | Some(Value::Null) => Vec::new(),
        Some(args) => serde_json::from_value(args.clone()).map_err(|err| {
            RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!("`args` is a list of {{key, value}} pairs: {err}"),
            )
        })?,
    };
    let rows = crate::cli::extension::listed(client)
        .await
        .map_err(|failure| match failure {
            crate::cli::Failure::Rpc(err) => err,
            crate::cli::Failure::Usage(why) | crate::cli::Failure::Gone(why) => {
                RpcError::new(rpc::code::UNKNOWN_OUTCOME, why)
            }
        })?;
    let names_agent = rows.iter().any(|row| {
        row.name == format!("{extension}.{command}")
            && row.args.iter().any(|arg| arg.key == "agent")
    });
    if names_agent && !args.iter().any(|pair| pair.key == "agent") {
        args.push(contracts::action::ActionPair {
            key: "agent".into(),
            value: agent.into(),
        });
    }
    if let Some(refused) = crate::cli::extension::refusal(&extension, &command, &args, &rows) {
        return Err(RpcError::new(rpc::code::INVALID_PARAMS, refused.text));
    }
    let run = contracts::action::RunParams {
        name: format!("{extension}.{command}"),
        args,
    };
    let result = client.request("action.run", &run).await?;
    Ok(success_text("action.run", &Value::Null, result))
}

struct CacheHinted(std::sync::Arc<Shim>);

impl Service<RoleServer> for CacheHinted {
    async fn handle_request(
        &self,
        request: ClientRequest,
        context: RequestContext<RoleServer>,
    ) -> Result<ServerResult, ErrorData> {
        let peer = context.peer.clone();
        let mut result = Service::handle_request(&self.0, request, context).await?;
        if let ServerResult::ListToolsResult(list) = &mut result {
            let known = self.0.tools.initialized();
            if !self.0.listed.swap(true, Ordering::SeqCst) {
                let shim = std::sync::Arc::clone(&self.0);
                tokio::spawn(async move { shim.reach_the_daemon(peer, known).await });
            }
            list.ttl_ms = Some(if known { TOOLS_TTL_MS } else { 0 });
            list.cache_scope = Some(CacheScope::Public);
        }
        Ok(result)
    }

    async fn handle_notification(
        &self,
        notification: ClientNotification,
        context: NotificationContext<RoleServer>,
    ) -> Result<(), ErrorData> {
        Service::handle_notification(&self.0, notification, context).await
    }

    fn get_info(&self) -> ServerConfig {
        Service::get_info(&self.0)
    }

    fn supported_protocol_versions(
        &self,
    ) -> std::borrow::Cow<'static, [rmcp::model::ProtocolVersion]> {
        Service::supported_protocol_versions(&self.0)
    }
}

impl ServerHandler for Shim {
    fn supported_protocol_versions(
        &self,
    ) -> std::borrow::Cow<'static, [rmcp::model::ProtocolVersion]> {
        std::borrow::Cow::Borrowed(rmcp::model::ProtocolVersion::known_up_to(
            &rmcp::model::ProtocolVersion::V_2025_11_25,
        ))
    }

    fn get_info(&self) -> ServerConfig {
        ServerConfig::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_tool_list_changed()
                .build(),
        )
        .with_server_info(Implementation::new("roundup", env!("CARGO_PKG_VERSION")))
    }

    async fn list_tools(
        &self,
        request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, ErrorData> {
        let tools = match request.and_then(|r| r.cursor) {
            Some(_) => Vec::new(),
            None => self
                .offered()
                .await
                .iter()
                .map(|offer| with_arguments(&offer.tool))
                .collect(),
        };
        Ok(ListToolsResult::with_all_items(tools))
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, ErrorData> {
        if self.listed.load(Ordering::SeqCst) {
            let _ = tokio::time::timeout(RECONNECT_WAIT, self.report_channel()).await;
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
        let offered = self.offered().await;
        let offer = offered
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
                if err.code == rpc::code::UNKNOWN_OUTCOME && !err.message.contains("; started: ") {
                    body = format!("{}: {body}; the call may have been applied", request.name);
                }
                Ok(CallToolResult::error(vec![ContentBlock::text(body)]).into())
            }
            Err(gone) => {
                let body = match gone {
                    Gone::Unreachable(_, cause) => {
                        let line = cause.map_or(String::new(), |cause| format!("\n{cause}"));
                        format!("{}: {gone}; the call was not sent{line}", request.name)
                    }
                    Gone::Denied(_) => format!("{}: {gone}; the call was not sent", request.name),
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
            std::process::exit(1)
        }
    }
}

async fn serve(actor: Actor) -> Result<(), String> {
    let socket = rpc::socket_path().map_err(|err| err.to_string())?;
    let mut shim = Shim {
        socket,
        actor,
        tools: tokio::sync::OnceCell::new(),
        reported: tokio::sync::OnceCell::new(),
        listed: AtomicBool::new(false),
    };
    if machine::active() {
        let mut remote = tools(true);
        remote.retain(|offer| machine::offers(&offer.tool.name));
        shim.tools = tokio::sync::OnceCell::new_with(Some(remote));
        let id = shim.actor.id.clone();
        if shim.actor.kind == ActorKind::Agent {
            let _ = machine::spool(&id, "agent.channelUp", |_| serde_json::json!({ "id": id }));
        }
    }
    let shim = std::sync::Arc::new(shim);
    let served = serve_stdio(std::sync::Arc::clone(&shim)).await;
    shim.known_tools().await.map_err(|gone| gone.to_string())?;
    served
}

async fn serve_stdio(shim: std::sync::Arc<Shim>) -> Result<(), String> {
    let running = CacheHinted(shim)
        .serve(rmcp::transport::stdio())
        .await
        .map_err(|err| err.to_string())?;
    running
        .waiting()
        .await
        .map(|_| ())
        .map_err(|err| err.to_string())
}

fn offers(door: bool) -> Vec<Offered> {
    let mut offers = if door { door_tools() } else { tools(false) };
    let Ok(guide) = std::env::var("ROUNDUP_NAMING_GUIDE") else {
        return offers;
    };
    for offer in &mut offers {
        let more = match offer.method {
            "pad.create" => format!("Naming guide: {guide}"),
            "agent.spawn" => format!(
                "Naming guide: {guide} Supply an optional name, trimmed and at most 42 characters; sibling collisions receive a suffix. When name is omitted, the first prompt names the child if Automatic renaming is on, otherwise it keeps its current name."
            ),
            _ => continue,
        };
        let description = offer.tool.description.as_deref().unwrap_or_default();
        offer.tool.description = Some(format!("{description} {more}").into());
    }
    offers
}

#[cfg(test)]
mod reply_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod c4_policy;
#[cfg(test)]
mod naming_tests;
