//! G2g: what a user waits for from `agent.spawn` to Claude Code's first Terminal frame, split into
//! roundup's part (the `spawn_trace` stages of G2d) and Claude Code's part (`claude start`).

use std::collections::BTreeMap;
use std::io;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use rpc::Client;
use serde::Serialize;
use serde_json::{Value, json};
use time::OffsetDateTime;
use time::format_description::well_known::Rfc3339;
use tokio::process::Command;

use crate::budget::median;
use crate::measure::{ask, field, first_ping, ms, percentile};

/// Agents started per mode.
pub const AGENTS: usize = 10;
/// G2g: roundup's part may not have a p95 above this, in either mode.
pub const BUDGET_MS: f64 = 300.0;

pub const MODES: [(&str, bool); 2] = [("worktrees on", true), ("worktrees off", false)];
const STAGES: [&str; 5] = ["plan", "take", "add", "branch", "exec"];
const FIRST_FRAME_WITHIN: Duration = Duration::from_secs(60);
const SPARE_WITHIN: Duration = Duration::from_secs(60);

/// One Agent's start: its `spawn_trace` stages and the time from the exec to its first frame, in ms.
#[derive(Debug, Clone, Default, PartialEq, Serialize)]
pub struct Sample {
    pub stages: BTreeMap<String, f64>,
    pub claude_start: f64,
}

impl Sample {
    /// roundup's part: the sum of the `spawn_trace` stages.
    pub fn roundup(&self) -> f64 {
        self.stages.values().sum()
    }
}

/// Each mode's samples, in the order the Agents started.
pub type Run = BTreeMap<String, Vec<Sample>>;

#[derive(Debug, Serialize)]
pub struct Figure {
    pub median: f64,
    pub p95: f64,
}

fn figure(values: Vec<f64>) -> Figure {
    Figure {
        median: median(&values),
        p95: percentile(values, 0.95),
    }
}

/// One mode's figures: each stage, roundup's part and Claude Code's part.
#[derive(Debug, Serialize)]
pub struct Summary {
    pub stages: BTreeMap<String, Figure>,
    pub roundup: Figure,
    pub claude: Figure,
}

pub fn summarize(samples: &[Sample]) -> Summary {
    let stages = STAGES
        .iter()
        .filter(|stage| samples.iter().any(|s| s.stages.contains_key(**stage)))
        .map(|stage| {
            let values = samples
                .iter()
                .map(|s| s.stages.get(*stage).copied().unwrap_or(0.0))
                .collect();
            ((*stage).to_owned(), figure(values))
        })
        .collect();
    Summary {
        stages,
        roundup: figure(samples.iter().map(Sample::roundup).collect()),
        claude: figure(samples.iter().map(|s| s.claude_start).collect()),
    }
}

/// One row per mode and stage, then the two parts.
pub fn table(run: &Run) -> Vec<String> {
    let mut lines = Vec::new();
    for (mode, samples) in run {
        let summary = summarize(samples);
        let row = |name: &str, f: &Figure| {
            format!(
                "spawn {mode:<14} {name:<13} median {:>8.1} ms  p95 {:>8.1} ms",
                f.median, f.p95
            )
        };
        for stage in STAGES {
            if let Some(f) = summary.stages.get(stage) {
                lines.push(row(stage, f));
            }
        }
        lines.push(row("roundup", &summary.roundup));
        lines.push(row("claude start", &summary.claude));
    }
    lines
}

/// The modes whose roundup part has a p95 over [`BUDGET_MS`], with that p95.
pub fn over_budget(run: &Run) -> Vec<(String, f64)> {
    run.iter()
        .map(|(mode, samples)| (mode.clone(), summarize(samples).roundup.p95))
        .filter(|(_, p95)| *p95 > BUDGET_MS)
        .collect()
}

/// Add the run's parts to the report `perf` wrote at `out`, under `spawn`.
pub fn record(out: &Path, run: &Run) -> io::Result<()> {
    let mut report: Value = match std::fs::read(out) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::other)?,
        Err(err) if err.kind() == io::ErrorKind::NotFound => json!({}),
        Err(err) => return Err(err),
    };
    let spawn: BTreeMap<&String, Summary> = run
        .iter()
        .map(|(mode, samples)| (mode, summarize(samples)))
        .collect();
    let spawn = serde_json::to_value(spawn).map_err(io::Error::other)?;
    match report.as_object_mut() {
        Some(fields) => {
            fields.insert("spawn".to_owned(), spawn);
        }
        None => report = json!({ "spawn": spawn }),
    }
    if let Some(dir) = out.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(out, serde_json::to_vec_pretty(&report)?)
}

/// The Daemon's `spawn_trace` stages for Agent `id`, and the wall time (ns since the epoch) its
/// exec stage was logged at.
pub fn read_trace(log: &str, id: &str) -> io::Result<(BTreeMap<String, f64>, i128)> {
    let mark = format!("spawn_trace id={id} stage=");
    let mut stages = BTreeMap::new();
    let mut exec_at = None;
    for line in log.lines() {
        let Some((head, rest)) = line.split_once(&mark) else {
            continue;
        };
        let Some((stage, millis)) = rest.split_once(" ms=") else {
            continue;
        };
        let millis: f64 = millis.trim().parse().map_err(io::Error::other)?;
        if stage == "exec" {
            let stamp = head.split_whitespace().next().unwrap_or_default();
            let at = OffsetDateTime::parse(stamp, &Rfc3339).map_err(io::Error::other)?;
            exec_at = Some(at.unix_timestamp_nanos());
        }
        stages.insert(stage.to_owned(), millis);
    }
    let exec_at =
        exec_at.ok_or_else(|| io::Error::other(format!("no exec trace line for {id}")))?;
    Ok((stages, exec_at))
}

fn now_ns() -> i128 {
    OffsetDateTime::now_utc().unix_timestamp_nanos()
}

fn find_log(data: &Path) -> io::Result<PathBuf> {
    let direct = data.join("rupd.log");
    if direct.is_file() {
        return Ok(direct);
    }
    for entry in std::fs::read_dir(data)? {
        let nested = entry?.path().join("rupd.log");
        if nested.is_file() {
            return Ok(nested);
        }
    }
    Err(io::Error::other(format!(
        "no rupd.log under {}",
        data.display()
    )))
}

fn has_ready_spare(dir: &Path) -> bool {
    std::fs::read_dir(dir).is_ok_and(|entries| {
        entries.flatten().any(|entry| {
            let path = entry.path();
            path.extension().is_some_and(|ext| ext == "ready")
                || (path.is_dir() && has_ready_spare(&path))
        })
    })
}

/// The Agent's first Terminal frame: the Terminal's log is no longer empty.
async fn wait_for_first_frame(client: &Client, id: &str) -> io::Result<i128> {
    let give_up = Instant::now() + FIRST_FRAME_WITHIN;
    let mut poll = tokio::time::interval(Duration::from_millis(1));
    loop {
        let screen = ask(client, "terminal.screen", json!({ "id": id })).await?;
        if field(&screen, "offset").as_u64().unwrap_or(0) > 0 {
            return Ok(now_ns());
        }
        if Instant::now() > give_up {
            return Err(io::Error::other(format!("{id} drew no first frame")));
        }
        poll.tick().await;
    }
}

async fn git(dir: &Path, args: &[&str]) -> io::Result<()> {
    let out = Command::new("git")
        .current_dir(dir)
        .args(args)
        .output()
        .await?;
    if out.status.success() {
        return Ok(());
    }
    Err(io::Error::other(format!(
        "git {args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    )))
}

/// Start `agents` Agents one at a time in a fresh Daemon on a clone of `repo`, with `worktrees`
/// as given, and time each from the `agent.spawn` call to its first Terminal frame.
async fn one_mode(
    rupd: &Path,
    rup: &Path,
    claude: &Path,
    repo: &Path,
    worktrees: bool,
    agents: usize,
) -> io::Result<Vec<Sample>> {
    let dir = tempfile::tempdir()?;
    let project = dir.path().join("project");
    git(
        dir.path(),
        &[
            "clone",
            "-q",
            "--local",
            &repo.to_string_lossy(),
            &project.to_string_lossy(),
        ],
    )
    .await?;
    let data = std::path::absolute(dir.path().join("data"))?;
    let socket = dir.path().join("rupd.sock");
    let (mut command, _home) = crate::launch::daemon(rupd, &project)?;
    let mut child = command
        .env("RUPD_SOCKET", &socket)
        .env("ROUNDUP_DATA_DIR", &data)
        .env("ROUNDUP_RUP_BIN", rup)
        .env("ROUNDUP_CLAUDE_BIN", claude)
        .stdin(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| io::Error::other(format!("{}: {err}", rupd.display())))?;

    let result = async {
        first_ping(&socket, &mut child).await?;
        let client = Client::connect(&socket).await?;
        ask(
            &client,
            "project.setWorktrees",
            json!({ "on": worktrees, "check": null }),
        )
        .await?;
        let mut samples = Vec::with_capacity(agents);
        for _ in 0..agents {
            if worktrees {
                // The user starts Agents at their own pace, so each finds the Spare the last one's refill made.
                let give_up = Instant::now() + SPARE_WITHIN;
                let mut poll = tokio::time::interval(Duration::from_millis(50));
                while !has_ready_spare(&data) && Instant::now() < give_up {
                    poll.tick().await;
                }
            }
            let called = Instant::now();
            let node = ask(
                &client,
                "agent.spawn",
                json!({ "cwd": project.to_string_lossy(), "prompt": null, "parent": null }),
            )
            .await?;
            let id = field(&node, "id")
                .as_str()
                .ok_or_else(|| io::Error::other("agent.spawn returned no id"))?
                .to_owned();
            let frame = wait_for_first_frame(&client, &id).await?;
            let total = ms(called.elapsed());
            let (stages, exec_at) = read_trace(&std::fs::read_to_string(find_log(&data)?)?, &id)?;
            log::info!("spawn: {id} worktrees {worktrees}: {total:.1} ms to its first frame");
            samples.push(Sample {
                stages,
                claude_start: ((frame - exec_at) as f64 / 1e6).max(0.0),
            });
            ask(&client, "rail.remove", json!({ "id": id })).await?;
        }
        Ok(samples)
    }
    .await;
    crate::launch::finish(dir, &mut child, false, result).await
}

/// G2g: `agents` Agents per mode in `repo`, with the Daemon `rupd` and the program `claude`.
pub async fn measure(
    rupd: &Path,
    rup: &Path,
    claude: &Path,
    repo: &Path,
    agents: usize,
) -> io::Result<Run> {
    let repo = &std::path::absolute(repo)?;
    let mut run = Run::new();
    for (mode, worktrees) in MODES {
        run.insert(
            mode.to_owned(),
            one_mode(rupd, rup, claude, repo, worktrees, agents).await?,
        );
    }
    Ok(run)
}

/// The first `claude` on `PATH`.
pub fn find_claude() -> Option<PathBuf> {
    let path = std::env::var_os("PATH")?;
    std::env::split_paths(&path)
        .map(|dir| dir.join("claude"))
        .find(|candidate| candidate.is_file())
}
