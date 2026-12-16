//! U8892e on a Mac: finds the App's WebKit content process, runs `footprint <pid>`, saves its output for `just perf --webview-footprint` and prints the figure.
//! The driver that opens the Agents and Terminals reports how many it opened, or `--drive` launches the App and opens them.
#![allow(clippy::print_stderr)] // a command-line tool: its failures reach the user on stderr

use std::collections::BTreeMap;
use std::io;
use std::path::PathBuf;
use std::process::{Command, ExitCode};
use std::time::Duration;

use clap::Parser;
use perf::app::{self, Workload};
use perf::footprint::{drive_guard, judge};
use rpc::Client;
use serde_json::{Value, json};
use sysinfo::{ProcessesToUpdate, System};

/// Read the web view's footprint after 10 Agents and 10 Terminals were opened once.
#[derive(Parser)]
struct Args {
    /// Agents the driver opened.
    #[arg(long, default_value_t = 10)]
    agents: usize,
    /// Terminals the driver opened.
    #[arg(long, default_value_t = 10)]
    terminals: usize,
    /// The WebKit content process; found by name when it is the only one.
    #[arg(long)]
    pid: Option<u32>,
    #[arg(long)]
    drive: bool,
    #[arg(long, default_value = "target/perf-app/release/roundup")]
    app: PathBuf,
    #[arg(long)]
    evidence: Option<PathBuf>,
    #[arg(long, default_value = "target/perf-webview-footprint.txt")]
    out: PathBuf,
}

fn content_pid() -> Option<u32> {
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let mut found = system
        .processes()
        .iter()
        .filter(|(_, process)| process.name().to_string_lossy().contains("WebContent"))
        .map(|(pid, _)| pid.as_u32());
    let first = found.next()?;

    found.next().is_none().then_some(first)
}

fn app_content_pid(app_pid: u32) -> io::Result<u32> {
    let mut system = System::new();
    system.refresh_processes(ProcessesToUpdate::All, true);
    let candidates: Vec<String> = system
        .processes()
        .iter()
        .filter(|(_, process)| process.name().to_string_lossy().contains("WebContent"))
        .map(|(pid, _)| pid.as_u32().to_string())
        .collect();
    if candidates.is_empty() {
        return Err(io::Error::other("no WebContent process running"));
    }
    let script = "import ctypes,json,sys\nf=ctypes.CDLL('/usr/lib/libSystem.B.dylib').responsibility_get_pid_responsible_for_pid\nf.argtypes=[ctypes.c_int]; f.restype=ctypes.c_int\nprint(json.dumps({p:f(int(p)) for p in sys.argv[1:]}))";
    let mut args = vec!["-c".to_string(), script.to_string(), app_pid.to_string()];
    args.extend(candidates.iter().cloned());
    let output = Command::new("python3").args(&args).output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    let owners: BTreeMap<String, i32> =
        serde_json::from_slice(&output.stdout).map_err(io::Error::other)?;
    let app_owner = owners
        .get(&app_pid.to_string())
        .copied()
        .ok_or_else(|| io::Error::other("unresolved App responsibility"))?;
    let mut matched = candidates
        .into_iter()
        .filter(|pid| owners.get(pid).copied() == Some(app_owner));
    let first = matched
        .next()
        .ok_or_else(|| io::Error::other("no WebContent process owned by the launched App"))?;
    first.parse::<u32>().map_err(io::Error::other)
}

async fn drive_and_measure(args: &Args) -> io::Result<(u32, String)> {
    if let Some(dir) = &args.evidence {
        std::fs::create_dir_all(dir)?;
    }
    app::run(
        &args.app,
        Workload::Keystroke,
        args.evidence.as_deref(),
        async |socket, app_pid, project| {
            let client = tokio::time::timeout(Duration::from_secs(30), async {
                let mut tick = tokio::time::interval(Duration::from_millis(50));
                tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                loop {
                    tick.tick().await;
                    if let Ok(c) = Client::connect(socket).await {
                        break c;
                    }
                }
            })
            .await
            .map_err(|_| io::Error::other("timed out connecting to launched App Daemon"))?;

            let mut agent_ids = Vec::with_capacity(args.agents);
            for _ in 0..args.agents {
                let node: Value = client
                    .request(
                        "agent.spawn",
                        json!({"cwd": project, "prompt": null, "parent": null}),
                    )
                    .await
                    .map_err(io::Error::other)?;
                let id = node
                    .get("id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| io::Error::other("agent.spawn returned no id"))?
                    .to_string();
                agent_ids.push(id);
            }

            let agent_terminals: Vec<String> =
                tokio::time::timeout(Duration::from_secs(30), async {
                    let mut tick = tokio::time::interval(Duration::from_millis(100));
                    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
                    loop {
                        tick.tick().await;
                        let nodes: Value = client
                            .request("rail.tree", Value::Null)
                            .await
                            .map_err(io::Error::other)?;
                        let Some(list) = nodes.as_array() else {
                            continue;
                        };
                        if list.len() >= args.agents {
                            let terms: Vec<String> = list
                                .iter()
                                .filter_map(|n| {
                                    n.get("terminal_id")
                                        .and_then(Value::as_str)
                                        .map(ToString::to_string)
                                })
                                .collect();
                            if terms.len() >= args.agents {
                                break Ok::<_, io::Error>(terms);
                            }
                        }
                    }
                })
                .await
                .map_err(|_| io::Error::other("timed out waiting for spawned Agent terminals"))??;

            let mut opened_terminals = Vec::with_capacity(args.terminals);
            for i in 0..args.terminals {
                let owner = agent_ids.get(i % agent_ids.len().max(1)).cloned();
                let opened: Value = client
                    .request("terminal.open", json!({"workstream": owner}))
                    .await
                    .map_err(io::Error::other)?;
                let id = opened
                    .get("terminal_id")
                    .and_then(Value::as_str)
                    .ok_or_else(|| io::Error::other("terminal.open returned no terminal_id"))?
                    .to_string();
                opened_terminals.push(id);
            }

            let mut show_tick = tokio::time::interval(Duration::from_millis(200));
            show_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            for id in agent_terminals.iter().chain(opened_terminals.iter()) {
                client
                    .request("terminal.show", json!({"id": id}))
                    .await
                    .map_err(io::Error::other)?;
                show_tick.tick().await;
            }
            let mut settle = tokio::time::interval(Duration::from_secs(2));
            settle.tick().await;
            settle.tick().await;

            let web_pid = app_content_pid(app_pid)?;
            let output = Command::new("footprint")
                .arg(web_pid.to_string())
                .output()?;
            Ok((
                web_pid,
                String::from_utf8_lossy(&output.stdout).into_owned(),
            ))
        },
    )
    .await
}

#[tokio::main]
async fn main() -> ExitCode {
    perf::report::init();
    let args = Args::parse();
    let (pid, printed) = if args.drive {
        if let Err(err) = drive_guard(
            std::env::var("ROUNDUP_ALLOW_WINDOW").ok().as_deref(),
            std::env::consts::OS,
        ) {
            log::warn!("{err}");
            return ExitCode::from(2);
        }
        match drive_and_measure(&args).await {
            Ok(res) => res,
            Err(err) => {
                log::warn!("perf-footprint --drive failed: {err}");
                return ExitCode::from(2);
            }
        }
    } else {
        let Some(pid) = args.pid.or_else(content_pid) else {
            log::warn!("no single WebKit content process found; pass --pid");
            return ExitCode::from(2);
        };
        let printed = match Command::new("footprint").arg(pid.to_string()).output() {
            Ok(output) => String::from_utf8_lossy(&output.stdout).into_owned(),
            Err(error) => {
                log::warn!("footprint {pid} did not run: {error}");
                return ExitCode::from(2);
            }
        };
        (pid, printed)
    };
    if let Err(error) = std::fs::write(&args.out, &printed) {
        log::warn!("cannot write {}: {error}", args.out.display());
        return ExitCode::from(2);
    }
    let (code, line) = judge(&printed, pid, args.agents, args.terminals);
    if code == 2 {
        log::warn!("{line}");
    } else {
        println!("{line}");
    }

    ExitCode::from(code)
}
