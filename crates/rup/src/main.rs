#![allow(clippy::print_stderr)]

use std::io::Read;
use std::process::ExitCode;
use std::time::Duration;

use contracts::agent::{Brief, NodeId, SignalParams};
use contracts::{Actor, ActorKind};
use serde_json::{Value, json};

const CONTEXT_DEADLINE: Duration = Duration::from_secs(4);
const HAND_OVER_DEADLINE: Duration = Duration::from_millis(500);
pub(crate) const PERMISSION_DEADLINE: Duration = Duration::from_secs(3);

mod agy_approve;
mod ci_setup;
mod cli;
mod machine;
mod mcp;
mod pending;
mod seq;
mod share_pipe;
mod stop_handover;

#[derive(Default)]
struct Options {
    json: bool,
}

#[tokio::main(flavor = "current_thread")]
async fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut rest = args.iter().map(String::as_str).peekable();
    let mut options = Options::default();
    while let Some(&option) = rest.peek() {
        match option {
            "--json" => options.json = true,
            _ => break,
        }
        rest.next();
    }
    let mut command: Vec<&str> = rest.collect();
    if let [first, .., "--json"] = command[..]
        && matches!(
            first,
            "ping"
                | "busy"
                | "mcp"
                | "signal"
                | "context"
                | "urgent"
                | "permission"
                | "agy-approve"
                | "stop-handover"
        )
    {
        options.json = true;
        command.pop();
    }
    if options.json
        && matches!(
            command.first(),
            Some(
                &("mcp"
                    | "signal"
                    | "context"
                    | "urgent"
                    | "permission"
                    | "agy-approve"
                    | "stop-handover")
            )
        )
    {
        cli::report_failure(
            true,
            "--json applies to ping and the commands of rup help; mcp owns stdout for the protocol",
        );
        return ExitCode::from(2);
    }
    let outcome = match command[..] {
        ["--version" | "-V"] => {
            println!("rup {}", env!("CARGO_PKG_VERSION"));
            return ExitCode::SUCCESS;
        }
        ["ci", "setup", ref flags @ ..] => ci_setup::run(flags),
        ["relay"] => machine::relay().await,
        ["share-pipe"] => share_pipe::run().await,
        ["ping"] => ping(&options).await,
        ["busy"] => busy(&options).await,
        ["signal", agent_id] if !agent_id.starts_with('-') => signal(agent_id).await,
        ["signal", ..] => Err("usage: rup signal <agent-id>".into()),
        ["agy-approve", ref flags @ ..] => agy_approve::run(flags).await,
        ["stop-handover", agent_id] if !agent_id.starts_with('-') => {
            stop_handover::run(agent_id).await;
            return ExitCode::SUCCESS;
        }
        ["stop-handover", ..] => Err("usage: rup stop-handover <agent-id>".into()),
        ["context", agent_id] if !agent_id.starts_with('-') => return context(agent_id).await,
        ["context", ..] => Err("usage: rup context <agent-id>".into()),
        ["urgent", agent_id] if !agent_id.starts_with('-') => return urgent(agent_id).await,
        ["urgent", ..] => Err("usage: rup urgent <agent-id>".into()),
        ["permission", agent_id] if !agent_id.starts_with('-') => {
            return permission(agent_id).await;
        }
        ["permission", ..] => Err("usage: rup permission <agent-id>".into()),
        ["mcp"] => return mcp::run(Actor::user()).await,
        ["mcp", agent_id] => {
            let agent = Actor {
                kind: ActorKind::Agent,
                id: agent_id.to_owned(),
                parent: None,
            };
            return mcp::run(agent).await;
        }
        [] | ["--help" | "-h"] => {
            print!("{}", cli::help_text());
            return ExitCode::SUCCESS;
        }
        _ => return cli::run(args).await,
    };
    match outcome {
        Ok(()) => ExitCode::SUCCESS,
        Err(err) => {
            cli::report_failure(options.json, &err);
            ExitCode::FAILURE
        }
    }
}

async fn ping(options: &Options) -> Result<(), String> {
    let socket = rpc::socket_path().map_err(|err| err.to_string())?;
    let client = rpc::Client::connect(&socket)
        .await
        .map_err(|err| format!("no Daemon at {}: {err}", socket.display()))?;
    let actor = Actor::user();
    let reply = client
        .request("daemon.ping", Value::Null)
        .await
        .map_err(|err| err.to_string())?;
    if options.json {
        println!(
            "{}",
            json!({ "actor": actor, "socket": socket.display().to_string(), "result": reply })
        );
        return Ok(());
    }
    let word = |key: &str| reply.get(key)?.as_str().map(str::to_owned);
    println!(
        "rupd {} at {} for {}",
        reply.get("pid").unwrap_or(&Value::Null),
        socket.display(),
        word("project").unwrap_or_default()
    );
    Ok(())
}

async fn busy(options: &Options) -> Result<(), String> {
    let socket = rpc::socket_path().map_err(|err| err.to_string())?;
    let client = rpc::Client::connect(&socket)
        .await
        .map_err(|err| format!("no Daemon at {}: {err}", socket.display()))?;
    let reply = client
        .request("daemon.busy", Value::Null)
        .await
        .map_err(|err| err.to_string())?;
    cli::print_busy(&reply, options.json);
    Ok(())
}

async fn signal(agent_id: &str) -> Result<(), String> {
    let attempt =
        std::env::var("ROUNDUP_ATTEMPT").map_err(|_| "ROUNDUP_ATTEMPT is required".to_owned())?;
    let attempt = contracts::agent::Ordinal::parse(&attempt).ok_or_else(|| {
        "ROUNDUP_ATTEMPT must be a canonical positive signed 64-bit decimal".to_owned()
    })?;
    let mut input = String::new();
    std::io::stdin()
        .read_to_string(&mut input)
        .map_err(|err| format!("cannot read the payload: {err}"))?;
    let payload: Value =
        serde_json::from_str(&input).map_err(|err| format!("the payload is not JSON: {err}"))?;
    let signal = |report: String| SignalParams {
        id: agent_id.to_owned(),
        attempt: attempt.clone(),
        payload: agents::cut_payload(&payload),
        report: Some(report),
    };
    let Err(err) = machine::spool(agent_id, "agent.signal", |report| {
        json!(signal(report.to_owned()))
    }) else {
        return Ok(());
    };
    if machine::active() {
        return Err(format!("cannot spool the report: {err}"));
    }
    let handed = tokio::time::timeout(HAND_OVER_DEADLINE, async {
        let after = machine::last_spooled(agent_id).map_err(|err| err.to_string())?;
        identified(agent_id)
            .await?
            .request("agent.signal", signal(format!("{after}+")))
            .await
            .map_err(hung_up)
    });
    match handed.await {
        Ok(Ok(_)) => Ok(()),
        Ok(Err(why)) => Err(format!("cannot spool the report: {err}; {why}")),
        Err(_) => Err(format!(
            "cannot spool the report: {err}; the Daemon did not answer in time"
        )),
    }
}

async fn context(agent_id: &str) -> ExitCode {
    let told = tokio::time::timeout(CONTEXT_DEADLINE, brief(agent_id)).await;
    match told {
        Ok(Ok(brief)) => match agents::claude_code::read_start_context(&brief.stdout) {
            Ok(stdout) => print!("{stdout}"),
            Err(why) => {
                eprintln!("rup: no Brief: {why}");
                print!("{}", brief.stdout);
            }
        },
        Ok(Err(why)) => eprintln!("rup: no Context from the Daemon at {}: {why}", socket()),
        Err(_) => eprintln!(
            "rup: the Daemon at {} did not answer within {} s; no Context",
            socket(),
            CONTEXT_DEADLINE.as_secs()
        ),
    }
    ExitCode::SUCCESS
}

async fn urgent(agent_id: &str) -> ExitCode {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return ExitCode::SUCCESS;
    }
    let event = serde_json::from_str::<Value>(&input)
        .ok()
        .and_then(|payload| {
            payload
                .get("hook_event_name")
                .and_then(|name| name.as_str())
                .map(str::to_owned)
        })
        .unwrap_or_else(|| "PostToolUse".to_owned());
    match tokio::time::timeout(CONTEXT_DEADLINE, take_urgent(agent_id)).await {
        Ok(Ok(urgent)) if !urgent.text.is_empty() => {
            print!(
                "{}",
                agents::claude_code::hook_context(&event, &urgent.text)
            );
        }
        Ok(Ok(_)) => {}
        Ok(Err(why)) => eprintln!(
            "rup: no urgent Messages from the Daemon at {}: {why}",
            socket()
        ),
        Err(_) => eprintln!("rup: the Daemon at {} did not answer in time", socket()),
    }
    ExitCode::SUCCESS
}

async fn permission(agent_id: &str) -> ExitCode {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() {
        return ExitCode::SUCCESS;
    }
    let Ok(payload) = serde_json::from_str::<Value>(&input) else {
        return ExitCode::SUCCESS;
    };
    let asked = tokio::time::timeout(PERMISSION_DEADLINE, permission_verdict(agent_id, &payload));
    match asked.await {
        Ok(Ok(verdict)) if verdict.allow => print!("{}", agents::claude_code::permission_allow()),
        Ok(Ok(_)) => {}
        Ok(Err(why)) => eprintln!("rup: no permission verdict from {}: {why}", socket()),
        Err(_) => eprintln!("rup: the Daemon at {} did not answer in time", socket()),
    }
    ExitCode::SUCCESS
}

async fn permission_verdict(
    agent_id: &str,
    payload: &Value,
) -> Result<contracts::agent::PermissionVerdict, String> {
    ask_permission_advice(agent_id, agents::cut_payload(payload)).await
}

pub(crate) async fn ask_permission_advice(
    agent_id: &str,
    payload: Value,
) -> Result<contracts::agent::PermissionVerdict, String> {
    let client = identified(agent_id).await?;
    let reply = client
        .request(
            "agent.permissionAdvice",
            contracts::agent::PermissionParams {
                id: agent_id.to_owned(),
                payload,
            },
        )
        .await
        .map_err(hung_up)?;
    serde_json::from_value(reply).map_err(|err| format!("the reply is unreadable: {err}"))
}

async fn take_urgent(agent_id: &str) -> Result<contracts::message::Urgent, String> {
    let client = identified(agent_id).await?;
    let reply = client
        .request(
            "message.takeUrgent",
            NodeId {
                id: agent_id.to_owned(),
            },
        )
        .await
        .map_err(hung_up)?;
    serde_json::from_value(reply).map_err(|err| format!("the reply is unreadable: {err}"))
}

fn socket() -> String {
    rpc::socket_path().map_or_else(|err| err.to_string(), |path| path.display().to_string())
}

async fn brief(agent_id: &str) -> Result<Brief, String> {
    let client = identified(agent_id).await?;
    let reply = client
        .request(
            "agent.brief",
            NodeId {
                id: agent_id.to_owned(),
            },
        )
        .await
        .map_err(hung_up)?;
    serde_json::from_value(reply).map_err(|err| format!("the reply is unreadable: {err}"))
}

fn hung_up(err: rpc::RpcError) -> String {
    match err.code {
        rpc::code::UNKNOWN_OUTCOME => "rupd did not answer".to_owned(),
        _ => err.to_string(),
    }
}

async fn identified(agent_id: &str) -> Result<rpc::Client, String> {
    let socket = rpc::socket_path().map_err(|err| err.to_string())?;
    identified_at(&socket, agent_id).await
}

async fn identified_at(socket: &std::path::Path, agent_id: &str) -> Result<rpc::Client, String> {
    let client = rpc::Client::connect(socket)
        .await
        .map_err(|err| err.to_string())?;
    let actor = Actor {
        kind: ActorKind::Agent,
        id: agent_id.to_owned(),
        parent: None,
    };
    client
        .request("daemon.identify", json!({ "actor": actor }))
        .await
        .map_err(hung_up)?;
    Ok(client)
}

#[cfg(test)]
fn test_daemon(data: &std::path::Path) -> (std::sync::Arc<rupd::Daemon>, rupd::Watchers) {
    assert!(data.is_absolute());
    let (daemon, watchers) = rupd::Daemon::open(data).unwrap();
    (std::sync::Arc::new(daemon), watchers)
}

#[cfg(test)]
fn serve_test_daemon(
    socket: &std::path::Path,
    daemon: std::sync::Arc<rupd::Daemon>,
    watchers: rupd::Watchers,
) -> tokio::task::JoinHandle<std::io::Result<()>> {
    let listener = tokio::net::UnixListener::bind(socket).unwrap();
    tokio::spawn(rupd::serve(listener, daemon, watchers))
}

#[cfg(test)]
use rupd::test_support::ReplyState;

#[cfg(test)]
async fn reply_project(
    door: bool,
) -> (
    tempfile::TempDir,
    std::path::PathBuf,
    rpc::Client,
    std::sync::Arc<ReplyState>,
) {
    let dir = tempfile::tempdir().unwrap();
    let (daemon, watchers, state) = rupd::test_support::reply_daemon(dir.path(), door);
    let socket = dir.path().join("rpc.sock");
    let listener = tokio::net::UnixListener::bind(&socket).unwrap();
    tokio::spawn(rupd::serve(listener, std::sync::Arc::new(daemon), watchers));
    let user = rpc::Client::connect(&socket).await.unwrap();
    (dir, socket, user, state)
}
