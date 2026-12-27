#![allow(clippy::print_stderr)]

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, ExitCode};
use std::time::{Duration, Instant};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use clap::Parser;
use perf::app::{self, Workload};
use perf::footprint::{drive_guard, judge};
use perf::soak::{self, KIB_EACH_SECOND, PRINTING, SHOWN_SECONDS, TICK};
use rpc::Client;
use serde_json::{Value, json};
use sysinfo::{ProcessesToUpdate, System};

/// Read the web view's footprint after 10 Agents and 10 Terminals were opened once.
#[derive(Parser)]
struct Args {
    #[arg(long, default_value_t = 10)]
    agents: usize,
    #[arg(long, default_value_t = 10)]
    terminals: usize,
    #[arg(long)]
    pid: Option<u32>,
    #[arg(long)]
    drive: bool,
    #[arg(long, default_value = "target/perf-app/release/roundup")]
    app: PathBuf,
    #[arg(long)]
    evidence: Option<PathBuf>,
    #[arg(long, default_value_t = 0)]
    traffic_kib: usize,
    /// Only report; no limit is judged, so fewer than 10 of each is accepted.
    #[arg(long, requires = "evidence")]
    detail: bool,
    /// Keep the App in use this many minutes before the last reading: Terminals print at a steady rate, the shown one changes, and `soak.json` in `--evidence` gets the footprint of the App, the web view and the Daemon each minute.
    #[arg(long, default_value_t = 0, requires = "detail")]
    soak_minutes: u64,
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

async fn print_through(client: &Client, id: &str, kib: usize) -> io::Result<()> {
    let words = "roundup ".repeat(12);
    // A shell reads typed text far slower than it prints, so the shell prints it.
    let command = format!(
        "yes \"$(printf '\\033[38;5;75m{words}\\033[0m')\" | head -c {}\r",
        kib * 1024
    );
    client
        .request(
            "terminal.write",
            json!({"id": id, "data": STANDARD.encode(command)}),
        )
        .await
        .map(drop)
        .map_err(io::Error::other)
}

fn footprint(pid: u32) -> io::Result<String> {
    let output = Command::new("footprint").arg(pid.to_string()).output()?;

    Ok(String::from_utf8_lossy(&output.stdout).into_owned())
}

const OWNERS_TRACED: usize = 4;

struct Pids {
    app: u32,
    web: u32,
    daemon: u32,
}

fn listener_pid(socket: &Path) -> io::Result<u32> {
    let output = Command::new("lsof").arg("-t").arg(socket).output()?;

    String::from_utf8_lossy(&output.stdout)
        .lines()
        .next()
        .and_then(|pid| pid.trim().parse().ok())
        .ok_or_else(|| {
            io::Error::other(format!(
                "lsof names no process on {}: {}",
                socket.display(),
                String::from_utf8_lossy(&output.stderr)
            ))
        })
}

fn keep_detail(dir: &Path, at: &str, pids: &Pids) -> io::Result<()> {
    for (name, pid) in [
        ("app", pids.app),
        ("web", pids.web),
        ("daemon", pids.daemon),
    ] {
        for tool in ["footprint", "vmmap", "heap"] {
            let mut command = Command::new("sudo");
            command.args(["-n", tool]);
            if tool == "vmmap" {
                command.arg("--summary");
            }
            let output = command.arg(pid.to_string()).output()?;
            std::fs::write(
                dir.join(format!("{at}{name}.{tool}.txt")),
                [output.stdout, output.stderr].concat(),
            )?;
        }
    }
    Ok(())
}

/// Names what still points at a few of the web view's timing functions, one of the kinds a page
/// that keeps closed Terminals piles up.
fn keep_owners(dir: &Path, web: u32) -> io::Result<()> {
    let web = web.to_string();
    let listed = Command::new("sudo")
        .args(["-n", "heap", "-addresses=.*TimingFunction.*", &web])
        .output()?;
    let printed = String::from_utf8_lossy(&listed.stdout).into_owned();
    std::fs::write(dir.join("web.addresses.txt"), &printed)?;
    let addresses: Vec<&str> = printed
        .lines()
        .filter_map(|line| line.split_whitespace().find(|word| word.starts_with("0x")))
        .map(|word| word.trim_end_matches(':'))
        .collect();
    let each = (addresses.len() / OWNERS_TRACED).max(1);
    for (at, address) in addresses
        .iter()
        .step_by(each)
        .take(OWNERS_TRACED)
        .enumerate()
    {
        let traced = Command::new("sudo")
            .args(["-n", "leaks", &format!("--traceTree={address}"), &web])
            .output()?;
        std::fs::write(
            dir.join(format!("web.owner-{at}.txt")),
            [traced.stdout, traced.stderr].concat(),
        )?;
    }
    Ok(())
}

async fn soak(
    client: &Client,
    minutes: u64,
    dir: &Path,
    pids: &Pids,
    printing: &[String],
    shown: &[String],
) -> io::Result<()> {
    let started = Instant::now();
    let mut samples: Vec<Value> = Vec::new();
    let mut tick = tokio::time::interval(TICK);
    for turn in soak::turns(minutes, shown.len()) {
        tick.tick().await;
        if let Some(minute) = turn.sampled_minute {
            let taken = soak::sample(
                minute,
                started.elapsed(),
                &footprint(pids.app)?,
                &footprint(pids.web)?,
                &footprint(pids.daemon)?,
            )
            .map_err(io::Error::other)?;
            log::info!("{taken}");
            samples.push(taken);
            let kept = json!({
                "minutes": minutes, "terminals": shown.len(), "printing": printing.len(),
                "kib_each_second": KIB_EACH_SECOND, "shown_seconds": SHOWN_SECONDS, "samples": samples,
            });
            std::fs::write(dir.join("soak.json"), serde_json::to_vec_pretty(&kept)?)?;
        }
        if let Some(id) = turn.shows.and_then(|at| shown.get(at)) {
            client
                .request("terminal.show", json!({"id": id}))
                .await
                .map_err(io::Error::other)?;
        }
        for id in printing {
            print_through(client, id, KIB_EACH_SECOND).await?;
        }
    }
    Ok(())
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
                if args.traffic_kib > 0 && opened_terminals.contains(id) {
                    print_through(&client, id, args.traffic_kib).await?;
                }
            }
            let mut settle = tokio::time::interval(Duration::from_secs(2));
            settle.tick().await;
            settle.tick().await;

            let web_pid = app_content_pid(app_pid)?;
            if let (true, Some(dir)) = (args.detail, &args.evidence) {
                let pids = Pids {
                    app: app_pid,
                    web: web_pid,
                    daemon: listener_pid(socket)?,
                };
                if args.soak_minutes > 0 {
                    keep_detail(dir, "start-", &pids)?;
                    let printing = opened_terminals.get(..PRINTING).ok_or_else(|| {
                        io::Error::other(format!("a soak needs {PRINTING} Terminals to print in"))
                    })?;
                    let shown = [agent_terminals, opened_terminals.clone()].concat();
                    soak(&client, args.soak_minutes, dir, &pids, printing, &shown).await?;
                }
                keep_detail(dir, "", &pids)?;
                if args.soak_minutes > 0 {
                    keep_owners(dir, pids.web)?;
                }
            }
            Ok((web_pid, footprint(web_pid)?))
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
        let printed = match footprint(pid) {
            Ok(printed) => printed,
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
    if args.detail {
        println!("{printed}");
        return ExitCode::SUCCESS;
    }
    let (code, line) = judge(&printed, pid, args.agents, args.terminals);
    if code == 2 {
        log::warn!("{line}");
    } else {
        println!("{line}");
    }

    ExitCode::from(code)
}
