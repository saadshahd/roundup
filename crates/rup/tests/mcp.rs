#![allow(clippy::disallowed_methods)]
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
#[path = "common/served.rs"]
mod common;
use std::path::Path;
use std::process::{Output, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use common::Served;
use contracts::{Actor, ActorKind, IdentifyParams, Touch, Verb};
use rmcp::ServiceExt;
use rmcp::model::{CallToolRequestParams, CallToolResult, ProtocolVersion};
use rmcp::service::{RoleClient, RunningService};
use rpc::Client;
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWrite, AsyncWriteExt, BufReader};
use tokio::{net::UnixListener, process::Child, sync::mpsc};
#[path = "mcp/ax13312b_spawn_result.rs"]
mod ax13312b_spawn_result;
#[path = "mcp/byte_exact.rs"]
mod byte_exact;
#[path = "mcp/channel_up.rs"]
mod channel_up;
#[path = "mcp/extension_run.rs"]
mod extension_run;
#[path = "mcp/old_socket.rs"]
mod old_socket;
#[path = "mcp/project_open.rs"]
mod project_open;
#[path = "mcp/reconnect.rs"]
mod reconnect;
#[path = "mcp/removed_questions.rs"]
mod removed_questions;
#[path = "mcp/spawn_kind.rs"]
mod spawn_kind;
#[path = "mcp/spawn_timeout.rs"]
mod spawn_timeout;
#[path = "mcp/sww13412_spawn_worktree_wait.rs"]
mod sww13412_spawn_worktree_wait;
#[path = "mcp/todo_list.rs"]
mod todo_list;
#[path = "mcp/tool_lists.rs"]
mod tool_lists;
use tool_lists::expected_tools;
const BOUND: Duration = Duration::from_secs(20);
const CALL_BOUND: Duration = Duration::from_secs(90);

struct Shim {
    client: RunningService<RoleClient, ()>,
    child: Child,
}

fn start_rup_mcp(socket: &Path, agent: &str) -> Child {
    tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
        .args(if agent.is_empty() {
            vec!["mcp"]
        } else {
            vec!["mcp", agent]
        })
        .env("RUPD_SOCKET", socket)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .kill_on_drop(true)
        .spawn()
        .unwrap()
}

async fn spawn_shim(socket: &Path, agent: &str) -> Shim {
    let mut child = start_rup_mcp(socket, agent);
    let transport = (child.stdout.take().unwrap(), child.stdin.take().unwrap());
    let client = tokio::time::timeout(BOUND, ().serve(transport))
        .await
        .expect("the shim answered initialize")
        .unwrap();
    Shim { client, child }
}

impl Shim {
    async fn call(&self, tool: &str, arguments: Value) -> CallToolResult {
        let mut request = CallToolRequestParams::new(tool.to_owned());
        if let Value::Object(map) = arguments {
            request = request.with_arguments(map);
        }
        tokio::time::timeout(CALL_BOUND, self.client.call_tool(request))
            .await
            .expect("the shim answered the call")
            .unwrap()
    }
}

fn text(result: &CallToolResult) -> Value {
    let raw = result.content[0]
        .as_text()
        .expect("a text result")
        .text
        .clone();
    serde_json::from_str(&raw).unwrap()
}

struct Project {
    dir: tempfile::TempDir,
    socket: std::path::PathBuf,
    daemon: tokio::task::JoinHandle<std::io::Result<()>>,
}

fn start_daemon() -> Project {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let daemon = common::serve(dir.path(), &socket);
    Project {
        dir,
        socket,
        daemon,
    }
}

fn agent(id: &str) -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: id.into(),
        parent: None,
    }
}

async fn client_as(socket: &Path, actor: Actor) -> rpc::Client {
    let client = rpc::Client::connect(socket).await.unwrap();
    let claim = IdentifyParams { actor };
    if claim.actor.kind != ActorKind::User {
        client.request("daemon.identify", claim).await.unwrap();
    }
    client
}

async fn write_line(to: &mut (impl AsyncWrite + Unpin), message: &Value) {
    to.write_all(format!("{message}\n").as_bytes())
        .await
        .unwrap();
}

fn fake_daemon(socket: &Path, answered: &'static [&'static str]) -> mpsc::UnboundedReceiver<Value> {
    fake_daemon_answering_once(socket, answered, None)
}

fn fake_daemon_answering_once(
    socket: &Path,
    answered: &'static [&'static str],
    once: Option<&'static str>,
) -> mpsc::UnboundedReceiver<Value> {
    let first = Arc::new(AtomicBool::new(true));
    let listener = UnixListener::bind(socket).unwrap();
    let (seen, requests) = mpsc::unbounded_channel();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let seen = seen.clone();
            let first = first.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Ok(Some(line)) = lines.next_line().await {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let once = once.is_some_and(|method| request["method"] == method)
                        && first.swap(false, Ordering::SeqCst);
                    let reply = (once
                        || answered.iter().any(|method| request["method"] == *method))
                    .then(|| json!({ "jsonrpc": "2.0", "id": request["id"], "result": null }));
                    let _ = seen.send(request);
                    if let Some(reply) = reply {
                        write_line(&mut write, &reply).await;
                    }
                }
            });
        }
    });
    requests
}

#[tokio::test]
async fn a40_an_agent_cannot_call_the_ask_methods() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let mut requests = fake_daemon(
        &socket,
        &[
            "daemon.identify",
            "agent.channelUp",
            "rail.tree",
            "todo.list",
        ],
    );
    let shim = spawn_shim(&socket, "a1").await;
    let tools = shim.client.list_all_tools().await.unwrap();
    for name in ["ask_send", "ask_list", "ask_pick"] {
        assert!(!tools.iter().any(|tool| tool.name == name), "{name}");
        let error = tokio::time::timeout(
            BOUND,
            shim.client.call_tool(CallToolRequestParams::new(name)),
        )
        .await
        .expect("the shim refused the call")
        .unwrap_err();
        let rmcp::service::ServiceError::McpError(error) = error else {
            panic!("expected a protocol permission error for {name}: {error:?}");
        };
        assert_eq!(error.code.0, -32002, "{name}: {error:?}");
    }

    shim.call("todo_list", json!({})).await;
    loop {
        let request = tokio::time::timeout(BOUND, requests.recv())
            .await
            .unwrap()
            .unwrap();
        match request["method"].as_str().unwrap() {
            "daemon.identify" | "agent.channelUp" | "rail.tree" => {}
            "todo.list" => break,
            other => panic!("refused call reached the Daemon: {other}"),
        }
    }
    assert!(requests.try_recv().is_err());
}

#[tokio::test]
async fn m1_an_unknown_tool_keeps_its_invalid_params_error() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let _requests = fake_daemon(
        &socket,
        &["daemon.identify", "agent.channelUp", "rail.tree"],
    );
    let shim = spawn_shim(&socket, "a1").await;
    let error = shim
        .client
        .call_tool(CallToolRequestParams::new("unknown_tool"))
        .await
        .unwrap_err();
    let rmcp::service::ServiceError::McpError(error) = error else {
        panic!("expected a protocol error: {error:?}");
    };
    assert_eq!(error.code.0, -32602);
    assert_eq!(error.message, "no tool named unknown_tool");
}

async fn run_without_client(socket: &Path) -> Output {
    let mut child = start_rup_mcp(socket, "a1");
    drop(child.stdin.take());
    tokio::time::timeout(BOUND, child.wait_with_output())
        .await
        .expect("rup mcp exited")
        .unwrap()
}

fn assert_exit_1_with_one_line_naming(output: &Output, socket: &Path) {
    assert_eq!(output.status.code(), Some(1));
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert_eq!(stderr.lines().count(), 1, "{stderr}");
    assert!(stderr.contains(socket.to_str().unwrap()), "{stderr}");
}

#[tokio::test]
async fn af31_a_denied_socket_holds_no_call_on_the_mcp_shim() {
    use std::os::unix::fs::PermissionsExt;
    let dir = tempfile::tempdir().unwrap();
    let shut = dir.path().join("shut");
    std::fs::create_dir(&shut).unwrap();
    let socket = shut.join("rupd.sock");
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o0)).unwrap();
    let shim = spawn_shim(&socket, "a1").await;
    let result = shim.call("agent_context", json!({})).await;
    std::fs::set_permissions(&shut, std::fs::Permissions::from_mode(0o755)).unwrap();
    let shown = format!("{:?}", result.content);
    assert_eq!(result.is_error, Some(true), "{shown}");
    assert!(shown.contains("the sandbox denied the socket"), "{shown}");
    assert!(shown.contains(socket.to_str().unwrap()), "{shown}");
    assert!(!shut.join("pending-calls.json").exists());
}

#[tokio::test]
async fn m1_offers_one_tool_per_method_and_no_others() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;

    let tools = shim.client.list_all_tools().await.unwrap();

    let mut names: Vec<_> = tools.iter().map(|t| t.name.to_string()).collect();
    let mut expected = expected_tools();
    names.sort();
    expected.sort();
    assert_eq!(names, expected);
}

#[tokio::test]
async fn m2_a_created_todo_is_a_touch_by_the_calling_agent() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;

    let result = shim.call("todo_create", json!({ "title": "x" })).await;

    assert_eq!(result.is_error, Some(false));
    let created = text(&result);
    assert_eq!(created["title"], "x");
    let user = client_as(&project.socket, Actor::user()).await;
    let history = user
        .request("provenance.history", json!({ "item": "todo:1" }))
        .await
        .unwrap();
    let touches: Vec<Touch> = serde_json::from_value(history).unwrap();
    assert!(
        touches
            .iter()
            .any(|t| t.verb == Verb::Wrote && t.actor == agent("a1"))
    );
}

#[tokio::test]
async fn b12_a_call_is_made_as_the_agent_and_returns_the_daemons_result() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;

    let sent = shim
        .call(
            "message_send",
            json!({"to": "you", "kind": "note", "body": "hi", "from": {"kind": "user", "id": "you"}}),
        )
        .await;

    assert_eq!(sent.is_error, Some(false));
    let message = text(&sent);
    assert_eq!(message["id"], 1);
    assert_eq!(message["from"]["id"], "a1");
    assert_eq!(message["from"]["kind"], "agent");
    assert_eq!(message["status"], "delivered");
    assert_eq!(
        text(&shim.call("message_get", json!({"id": 1})).await),
        message
    );
    assert_eq!(
        text(&shim.call("message_list", json!({})).await),
        json!([message])
    );
    let other = spawn_shim(&project.socket, "a2").await;
    let refused = other.call("message_get", json!({"id": 1})).await;
    assert_eq!(refused.is_error, Some(true));
    assert_eq!(text(&refused)["code"], rpc::code::FORBIDDEN);
}

#[tokio::test]
async fn p15_tool_offered_and_touch_by_agent() {
    let project = start_daemon();
    let owner = client_as(&project.socket, agent("owner")).await;
    owner
        .request(
            "pad.create",
            json!({ "name": "notes", "text": "# Notes\n## Plan\n- one\n" }),
        )
        .await
        .unwrap();
    let shim = spawn_shim(&project.socket, "a1").await;

    let tools = shim.client.list_all_tools().await.unwrap();
    let appended = shim
        .call(
            "pad_appendSection",
            json!({ "name": "notes", "heading": "plan", "text": "- two", "expectedRevision": 1 }),
        )
        .await;
    let stale = shim
        .call(
            "pad_appendSection",
            json!({ "name": "notes", "heading": "plan", "text": "- three", "expectedRevision": 1 }),
        )
        .await;

    assert!(tools.iter().any(|t| t.name == "pad_appendSection"));
    assert_eq!(appended.is_error, Some(false));
    assert_eq!(text(&appended)["text"], "# Notes\n## Plan\n- one\n- two\n");
    assert_eq!(text(&appended)["revision"], 2);
    assert_eq!(stale.is_error, Some(true));
    assert_eq!(text(&stale)["code"], rpc::code::CONFLICT);
    let history = owner
        .request("provenance.history", json!({ "item": "pad:notes" }))
        .await
        .unwrap();
    let touches: Vec<Touch> = serde_json::from_value(history).unwrap();
    assert!(
        touches
            .iter()
            .any(|t| t.verb == Verb::Wrote && t.actor == agent("a1"))
    );
}

#[tokio::test]
async fn m2_a_daemon_error_is_a_tool_error_and_the_server_keeps_serving() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;

    let result = shim
        .call("pad_write", json!({ "name": "missing", "text": "mine" }))
        .await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(text(&result)["code"], rpc::code::NOT_FOUND);
    let after = shim.call("todo_create", json!({ "title": "after" })).await;
    assert_eq!(after.is_error, Some(false));
}

#[tokio::test]
async fn m3_no_daemon_exits_nonzero_with_one_line_naming_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("absent.sock");

    let output = run_without_client(&socket).await;

    assert_exit_1_with_one_line_naming(&output, &socket);
}

#[tokio::test]
async fn m3_a_daemon_that_never_answers_exits_nonzero_with_one_line_naming_the_socket() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("mute.sock");
    let _requests = fake_daemon(&socket, &[]);

    let output = run_without_client(&socket).await;

    assert_exit_1_with_one_line_naming(&output, &socket);
}

#[tokio::test]
async fn m5159a_a_slow_call_fails_alone_and_the_shim_stays_up() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    std::fs::write(dir.path().join("hot-cpu"), "650").unwrap();
    let _requests = fake_daemon(
        &socket,
        &[
            "daemon.identify",
            "agent.channelUp",
            "rail.tree",
            "todo.list",
        ],
    );
    let mut shim = spawn_shim(&socket, "a1").await;

    let (slow, prompted) = tokio::join!(
        shim.call("todo_create", json!({ "title": "x" })),
        shim.call("agent_prompt", json!({ "id": "a2", "text": "go" })),
    );
    let prompted = error_text(&prompted);
    assert!(prompted.contains("Daemon is busy"), "{prompted}");
    assert!(prompted.contains("message_list"), "{prompted}");
    assert!(prompted.contains("650% CPU"), "{prompted}");

    assert_eq!(slow.is_error, Some(true));
    let message = error_text(&slow);
    assert!(message.contains("todo_create"), "{message}");
    assert!(message.contains("10 s"), "{message}");
    assert!(message.contains("may still finish"), "{message}");
    assert!(message.contains("may have been applied"), "{message}");
    assert_eq!(shim.child.try_wait().unwrap(), None, "the shim exited");
    let after = shim.call("todo_list", json!({})).await;
    assert_eq!(after.is_error, Some(false), "the shim stays up");
}

#[tokio::test]
async fn m5159a_a_mute_rail_read_fails_one_call() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("fake.sock");
    let _requests = fake_daemon_answering_once(
        &socket,
        &["daemon.identify", "agent.channelUp", "todo.list"],
        Some("rail.tree"),
    );
    let mut shim = spawn_shim(&socket, "a1").await;

    let discard = shim.call("agent_discard", json!({ "id": "a2" })).await;

    assert_eq!(discard.is_error, Some(true));
    assert_eq!(shim.child.try_wait().unwrap(), None, "the shim exited");
    let after = shim.call("todo_list", json!({})).await;
    assert_eq!(after.is_error, Some(false), "the shim stays up");
}

#[tokio::test]
async fn m3_stdout_carries_only_protocol_messages_after_the_daemon_goes() {
    let project = start_daemon();
    let mut child = start_rup_mcp(&project.socket, "a1");
    let mut stdin = child.stdin.take().unwrap();
    let mut stdout = BufReader::new(child.stdout.take().unwrap()).lines();
    for message in [
        json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {
            "protocolVersion": ProtocolVersion::LATEST_WITH_INITIALIZE.as_str(),
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "0" },
        }}),
        json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }),
        json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call",
            "params": { "name": "todo_create", "arguments": { "title": "x" } } }),
    ] {
        write_line(&mut stdin, &message).await;
    }
    let mut lines = Vec::new();
    loop {
        let line = tokio::time::timeout(BOUND, stdout.next_line())
            .await
            .expect("the shim answered todo_create")
            .unwrap()
            .expect("stdout is open until the shim answers todo_create");
        let answers_create = serde_json::from_str::<Value>(&line).is_ok_and(|m| m["id"] == 2);
        lines.push(line);
        if answers_create {
            break;
        }
    }
    project.daemon.abort();
    let _ = project.daemon.await;

    write_line(
        &mut stdin,
        &json!({ "jsonrpc": "2.0", "id": 3, "method": "tools/call", "params": { "name": "todo_list" } }),
    )
    .await;
    loop {
        let next = tokio::time::timeout(CALL_BOUND, stdout.next_line()).await;
        let line = next.expect("no answer").unwrap().expect("stdout closed");
        let answers_list = serde_json::from_str::<Value>(&line).is_ok_and(|m| m["id"] == 3);
        lines.push(line);
        if answers_list {
            break;
        }
    }
    assert!(child.try_wait().unwrap().is_none());
    for line in &lines {
        let message: Value = serde_json::from_str(line).unwrap_or_else(|_| panic!("{line}"));
        assert_eq!(message["jsonrpc"], "2.0", "{line}");
    }
}

#[tokio::test(flavor = "multi_thread")]
async fn a28_an_mcp_spawn_with_a_name_shows_it_on_the_rail() {
    let served = Served::start("#!/bin/sh\nsleep 30\n", &[]).await;
    let client = rpc::Client::connect(&served.socket()).await.unwrap();
    let cwd = served.dir.path().to_string_lossy().into_owned();
    let caller = client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": null}),
        )
        .await
        .unwrap();
    let caller = caller["id"].as_str().unwrap().to_owned();
    let shim = spawn_shim(&served.socket(), &caller).await;

    let spawned = shim
        .call(
            "agent_spawn",
            json!({"cwd": cwd, "role":"job","order": {"kind": "work", "ask": "fix the build", "limits": []}, "name": "fix refresh race"}),
        )
        .await;
    assert_eq!(spawned.is_error, Some(false), "{spawned:?}");

    let tree = client.request("rail.tree", Value::Null).await.unwrap();
    let child = tree
        .as_array()
        .unwrap()
        .iter()
        .find(|node| node["parent"] == caller.as_str())
        .expect("a child under the caller");
    assert_eq!(child["name"], "fix refresh race");
}

#[tokio::test(flavor = "multi_thread")]
async fn m6_over_stdio_an_agents_workstream_shows_in_the_tree_with_its_door_started() {
    let served = Served::start("#!/bin/sh\nsleep 30\n", &[]).await;
    let client = rpc::Client::connect(&served.socket()).await.unwrap();
    let cwd = served.dir.path().to_string_lossy().into_owned();
    let caller = client
        .request(
            "agent.spawn",
            json!({"cwd": cwd, "prompt": null, "parent": null}),
        )
        .await
        .unwrap();
    let caller = caller["id"].as_str().unwrap().to_owned();
    let shim = spawn_shim(&served.socket(), &caller).await;

    let made = shim
        .call(
            "rail_createWorkstream",
            json!({"name": "x", "parent": null}),
        )
        .await;
    assert_eq!(made.is_error, Some(false), "{made:?}");
    let node = text(&made);
    let id = node["id"].as_str().unwrap().to_owned();
    let started = shim.call("rail_startDoor", json!({"id": id})).await;
    assert_eq!(started.is_error, Some(false), "{started:?}");
    let nested = shim
        .call(
            "rail_createWorkstream",
            json!({"name": "y", "parent": caller}),
        )
        .await;

    assert_eq!(nested.is_error, Some(true));
    assert_eq!(text(&nested)["code"], rpc::code::CONFLICT);
    let tree = client.request("rail.tree", Value::Null).await.unwrap();
    let nodes = tree.as_array().unwrap();
    let workstream = nodes.iter().find(|n| n["id"] == id.as_str()).unwrap();
    assert_eq!(workstream["name"], "x");
    assert!(workstream["parent"].is_null());
    assert!(!workstream["attempt"].is_null(), "its Door is started");
    assert!(nodes.iter().all(|n| n["name"] != "y"));
    let touches = client
        .request("provenance.history", json!({"item": format!("rail:{id}")}))
        .await
        .unwrap();
    assert_eq!(touches[0]["actor"]["id"], caller.as_str());
    assert_eq!(touches[0]["actor"]["kind"], "agent");
}

fn m17_daemon(socket: &Path, reply: Value) -> tokio::task::JoinHandle<()> {
    let listener = UnixListener::bind(socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let reply = reply.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let result = if request["method"] == "rail.tree" {
                        json!([
                            {"id":"a1", "kind":"workstream", "name":"Door", "parent":null, "order":0, "can_resume":false, "stray":[]},
                            {"id":"door", "kind":"workstream", "name":"Research", "parent":null, "order":1, "can_resume":false, "stray":[]},
                            {"id":"child", "kind":"agent", "name":"Writer", "parent":"door", "order":0, "can_resume":false, "stray":[]}
                        ])
                    } else {
                        reply.clone()
                    };
                    write_line(
                        &mut write,
                        &json!({"jsonrpc":"2.0", "id":request["id"], "result":result}),
                    )
                    .await;
                }
            });
        }
    })
}

#[tokio::test]
async fn m17_every_offered_unit_method_acknowledges_its_action() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("unit.sock");
    let server = m17_daemon(&socket, Value::Null);
    let shim = spawn_shim(&socket, "a1").await;
    let tools = shim.client.list_all_tools().await.unwrap();
    assert!(
        tools.iter().any(|tool| tool.name == "agent_digest"),
        "the fixture must be a Door to cover its unit methods"
    );
    for method in contracts::methods::METHODS
        .iter()
        .filter(|m| m.result == "null")
    {
        let name = method.name.replace('.', "_");
        if !tools.iter().any(|t| t.name == name) {
            continue;
        }
        let (args, expected) = match method.name {
            "deliverable.remove" => (
                json!({"project":"project-a","id":"published-42"}),
                "removed publication published-42",
            ),
            "pad.export" => (
                json!({"name":"notes","path":"/tmp/notes.md"}),
                "exported Pad notes to /tmp/notes.md",
            ),
            "agent.discard" => (json!({"id":"child"}), "discarded Worktree of Agent Writer"),
            "rail.move" => (
                json!({"id":"child","parent":"door"}),
                "moved Writer to Research",
            ),
            "project.setWorktrees" => (json!({"on":false}), "disabled Worktrees"),
            "project.rename" => (
                json!({"name":"New name"}),
                "requested renaming Project to New name",
            ),
            "terminal.show" => (json!({"id":"t1"}), "showing Terminal t1"),
            "terminal.close" => (json!({"id":"t1"}), "accepted terminal close"),
            "agent.interrupt" => (json!({"id":"t1"}), "accepted agent interrupt"),
            "agent.prompt" => (json!({"id":"t1"}), "accepted agent prompt"),
            "agent.stop" => (json!({"id":"t1"}), "accepted agent stop"),
            "agent.postSpots" => (json!({"id":"t1"}), "accepted agent postSpots"),
            "feedback.draft" => (json!({"text":"x"}), "accepted feedback draft"),
            "terminal.kill" => (json!({"id":"t1"}), "accepted terminal kill"),
            "terminal.resize" => (json!({"id":"t1"}), "accepted terminal resize"),
            "terminal.write" => (json!({"id":"t1"}), "accepted terminal write"),
            other => panic!("add an acknowledgement fixture for offered unit method {other}"),
        };
        let result = shim.call(&name, args).await;
        assert_eq!(result.is_error, Some(false), "{name}");
        assert_eq!(
            result.content[0].as_text().unwrap().text,
            expected,
            "{name}"
        );
    }
    server.abort();
}

#[tokio::test]
async fn m17_project_rename_acknowledges_request_not_completion() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;
    let result = shim.call("project_rename", json!({"name":"Renamed"})).await;
    assert_eq!(result.is_error, Some(false));
    assert_eq!(
        result.content[0].as_text().unwrap().text,
        "requested renaming Project to Renamed"
    );
    project.daemon.abort();
}

#[tokio::test]
async fn m17_data_results_keep_their_json_text() {
    for value in [
        json!({"id":1}),
        json!([1, "two"]),
        json!("plain text"),
        json!(42),
        json!(true),
        Value::Null,
    ] {
        let dir = tempfile::tempdir().unwrap();
        let socket = dir.path().join("data.sock");
        let server = m17_daemon(&socket, value.clone());
        let shim = spawn_shim(&socket, "a1").await;
        let result = shim.call("rail_remove", json!({"id":"child"})).await;
        assert_eq!(result.is_error, Some(false));
        assert_eq!(result.content[0].as_text().unwrap().text, value.to_string());
        server.abort();
    }
}

#[path = "mcp/children.rs"]
mod children;
#[tokio::test]
async fn p2544d_mcp_write_preserves_conflict_code() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;
    shim.call("pad_create", json!({"name": "notes", "text": "original"}))
        .await;
    shim.call(
        "pad_write",
        json!({"name": "notes", "text": "winner", "expectedRevision": 1}),
    )
    .await;
    let stale = shim
        .call(
            "pad_write",
            json!({"name": "notes", "text": "loser", "expectedRevision": 1}),
        )
        .await;
    assert_eq!(stale.is_error, Some(true));
    assert_eq!(text(&stale)["code"], rpc::code::CONFLICT);
    assert!(
        text(&stale)["message"]
            .as_str()
            .unwrap()
            .contains("revision 2")
    );
}

#[path = "mcp/names.rs"]
mod names;

#[tokio::test]
async fn t19_mcp_reopen_uses_agent_identity() {
    let project = start_daemon();
    let user = client_as(&project.socket, Actor::user()).await;
    user.request("todo.create", json!({"title":"ship"}))
        .await
        .unwrap();
    user.request("todo.complete", json!({"id":1}))
        .await
        .unwrap();
    let shim = spawn_shim(&project.socket, "a1").await;
    let result = shim
        .call("todo_reopen", json!({"id":1,"actor":Actor::user()}))
        .await;
    assert_ne!(result.is_error, Some(true));
    assert_eq!(text(&result)["done"], false);
    let history = user
        .request("todo.getHistory", json!({"id":1}))
        .await
        .unwrap();
    assert_eq!(history["changes"][2]["actor"], json!(agent("a1")));
    let touches = user
        .request("provenance.history", json!({"item":"todo:1"}))
        .await
        .unwrap();
    let writes: Vec<_> = touches
        .as_array()
        .unwrap()
        .iter()
        .filter(|touch| touch["verb"] == "wrote")
        .collect();
    assert_eq!(writes.len(), 3);
    assert_eq!(writes[2]["actor"], json!(agent("a1")));
    let list = user.request("todo.list", Value::Null).await.unwrap();
    let result = shim.call("todo_reopen", json!({"id":99})).await;
    assert_eq!(result.is_error, Some(true));
    assert_eq!(user.request("todo.list", Value::Null).await.unwrap(), list);
    let _ = shim.client.cancel().await;
}

#[tokio::test]
async fn t21_an_agent_comment_names_its_author_over_mcp_and_cli() {
    let project = start_daemon();
    let user = client_as(&project.socket, Actor::user()).await;
    user.request("todo.create", json!({"title":"ship"}))
        .await
        .unwrap();
    let shim = spawn_shim(&project.socket, "a1").await;
    let result = shim
        .call(
            "todo_comment",
            json!({"id":1,"body":"which branch?","author":Actor::user()}),
        )
        .await;
    assert_ne!(result.is_error, Some(true));
    let thread = user
        .request("todo.comments", json!({"id":1}))
        .await
        .unwrap();
    assert_eq!(thread[0]["author"], json!(agent("a1")));
    assert_eq!(thread[0]["read"], false);
}

#[tokio::test]
async fn t28_an_agent_adds_and_removes_a_ref_over_mcp_and_cli() {
    let project = start_daemon();
    let user = client_as(&project.socket, Actor::user()).await;
    let key = user.request("daemon.ping", Value::Null).await.unwrap()["projectKey"]
        .as_str()
        .unwrap()
        .to_owned();
    user.request("todo.create", json!({"title":"ship"}))
        .await
        .unwrap();
    user.request("pad.create", json!({"name":"notes","text":"## Plan\nx\n"}))
        .await
        .unwrap();
    let url = format!("roundup://pad/notes?project={key}#Plan");
    let shim = spawn_shim(&project.socket, "a1").await;
    let result = shim.call("todo_addRef", json!({"id":1,"url":url})).await;
    assert_ne!(result.is_error, Some(true));
    let todo = user.request("todo.get", json!({"id":1})).await.unwrap();
    assert_eq!(todo["refs"], json!([url]));
    let touches = user
        .request("provenance.history", json!({"item":"todo:1"}))
        .await
        .unwrap();
    assert!(
        touches
            .as_array()
            .unwrap()
            .iter()
            .any(|t| t["verb"] == "wrote" && t["actor"] == json!(agent("a1")))
    );
    let result = shim.call("todo_removeRef", json!({"id":1,"url":url})).await;
    assert_ne!(result.is_error, Some(true));
    let rup = |args: Vec<&str>| {
        tokio::process::Command::new(env!("CARGO_BIN_EXE_rup"))
            .args(args)
            .env("RUPD_SOCKET", &project.socket)
            .env("ROUNDUP_AGENT", "a1")
            .output()
    };
    let added = rup(vec!["todo", "ref", "add", "1", &url]).await.unwrap();
    assert!(added.status.success(), "{added:?}");
    let todo = user.request("todo.get", json!({"id":1})).await.unwrap();
    assert_eq!(todo["refs"], json!([url]));
    let removed = rup(vec!["todo", "ref", "remove", "1", &url]).await.unwrap();
    assert!(removed.status.success(), "{removed:?}");
    let todo = user.request("todo.get", json!({"id":1})).await.unwrap();
    assert_eq!(todo["refs"], json!([]));
}

#[tokio::test]
async fn t4902_public_todo_contract_has_no_duration() {
    let project = start_daemon();
    let shim = spawn_shim(&project.socket, "a1").await;
    let tools = shim.client.list_all_tools().await.unwrap();
    for tool in tools.iter().filter(|tool| tool.name.starts_with("todo_")) {
        let wire = serde_json::to_value(tool).unwrap();
        assert!(!wire.to_string().contains("estimate_minutes"), "{wire}");
    }
    let created = shim
        .call("todo_create", json!({"title":"ship", "body":"keep"}))
        .await;
    assert_ne!(created.is_error, Some(true));
    let made = text(&created);
    assert!(made.get("estimate_minutes").is_none());
    let updated = shim
        .call("todo_update", json!({"id":made["id"], "title":"saved"}))
        .await;
    assert_ne!(updated.is_error, Some(true));
    let got = shim.call("todo_get", json!({"id":made["id"]})).await;
    assert_ne!(got.is_error, Some(true));
    let got = text(&got);
    assert!(got.get("estimate_minutes").is_none());
    assert_eq!(got["title"], "saved");
    assert_eq!(got["body"], "keep");
    assert_eq!(got["creator"], json!(agent("a1")));
}
fn error_text(result: &CallToolResult) -> String {
    assert_eq!(result.is_error, Some(true), "{result:?}");
    result.content[0].as_text().unwrap().text.clone()
}

#[tokio::test]
async fn m5159c_no_checkpoint_surface_remains() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("none.sock");
    let _server = m17_daemon(&socket, Value::Null);
    let shim = spawn_shim(&socket, "a1").await;
    let tools = shim.client.list_all_tools().await.unwrap();
    let methods: Vec<_> = contracts::methods::METHODS.iter().map(|m| m.name).collect();
    for gone in [
        "checkpoint_write",
        "checkpoint_list",
        "workstream_rewindPlan",
    ] {
        assert!(tools.iter().all(|tool| tool.name != gone), "{gone}");
    }
    for gone in [
        "checkpoint.write",
        "checkpoint.list",
        "workstream.rewindPlan",
    ] {
        assert!(!methods.contains(&gone), "{gone}");
    }
}

#[tokio::test]
async fn m13382_an_unknown_end_cause_does_not_fail_agent_context_and_rail_tree() {
    let dir = tempfile::tempdir().unwrap();
    let socket = dir.path().join("rupd.sock");
    let reply = json!({"ask": {"to": "a2"}, "peers": []});
    let listener = UnixListener::bind(&socket).unwrap();
    tokio::spawn(async move {
        loop {
            let (stream, _) = listener.accept().await.unwrap();
            let reply = reply.clone();
            tokio::spawn(async move {
                let (read, mut write) = stream.into_split();
                let mut lines = BufReader::new(read).lines();
                while let Some(line) = lines.next_line().await.unwrap() {
                    let request: Value = serde_json::from_str(&line).unwrap();
                    let result = if request["method"] == "rail.tree" {
                        json!([
                            {"id":"a1", "kind":"agent", "name":"Napper", "parent":null, "order":0, "can_resume":true, "stray":[], "ended_by":"napping"},
                            {"id":"a2", "kind":"agent", "name":"Sleeper", "parent":null, "order":1, "can_resume":true, "stray":[], "ended_by":"asleep"}
                        ])
                    } else {
                        reply.clone()
                    };
                    write_line(
                        &mut write,
                        &json!({"jsonrpc":"2.0", "id":request["id"], "result":result}),
                    )
                    .await;
                }
            });
        }
    });
    let shim = spawn_shim(&socket, "a1").await;

    let context = shim.call("agent_context", json!({})).await;
    assert_ne!(context.is_error, Some(true), "{context:?}");
    assert_eq!(text(&context)["peers"], json!([]));

    let tree = shim.call("rail_tree", json!({})).await;
    assert_ne!(tree.is_error, Some(true), "{tree:?}");
    let nodes = text(&tree);
    assert_eq!(nodes[0]["ended_by"], "unknown", "{nodes}");
    assert_eq!(nodes[1]["ended_by"], "asleep", "{nodes}");
}
