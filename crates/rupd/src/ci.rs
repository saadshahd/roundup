//! HU11a: `rupd --ci --run <run key>` runs one step of a Todo headless on a CI runner. It reads
//! the run's payload from `origin`, seeds a scratch Project from it, loads the Extension the
//! payload names with the capabilities it granted and lets that Extension start the step's Agent.
//! The log holds the run key, step names and errors, never Todo text or Agent output. HU20a: a
//! finished step pushes each Agent's saved conversation, and a payload with `resume_of` continues
//! the conversation the run it names saved instead of starting the Extension's step.

use std::collections::BTreeMap;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine as _;
use base64::engine::general_purpose::STANDARD;
use contracts::ci::{CiKind, CiPayload};
use contracts::terminal::{CatchUp, CatchUpParams};
use contracts::{Actor, EventData, Kind};
use serde_json::{Value, json};
use tokio::net::{UnixListener, UnixStream};

use crate::ci_notes as notes;
use crate::{Conn, Daemon, Observers};
use outbox::Outbox;

mod after;
mod outbox;

pub use after::{After, after};

/// How long the Extension has to load before the step is given up.
const LOAD_BOUND: Duration = Duration::from_secs(30);

/// The action every CI-capable Extension declares; its args are the step's context.
const STEP_ACTION: &str = "ci.step";
const LAND_ACTION: &str = "ci.land";
const LAND_FILE: &str = "land.jsonl";

/// IC8900g: the Agents' Terminals are read when one prints; this pass keeps a read the signal
/// missed. The outbox pushes what was read every `PUSH_EVERY`.
const REPAIR_EVERY: Duration = Duration::from_secs(5);

enum Due {
    Output,
    Repair,
}

/// When the Terminals are read: on a Terminal's output, or on the repair pass.
struct Pace {
    output: Arc<tokio::sync::Notify>,
    repair: tokio::time::Interval,
    watching: std::collections::HashSet<String>,
    forwarders: tokio::task::JoinSet<()>,
}

impl Pace {
    fn new() -> Self {
        Self {
            output: Arc::new(tokio::sync::Notify::new()),
            repair: tokio::time::interval_at(
                tokio::time::Instant::now() + REPAIR_EVERY,
                REPAIR_EVERY,
            ),
            watching: std::collections::HashSet::new(),
            forwarders: tokio::task::JoinSet::new(),
        }
    }

    async fn due(&mut self) -> Due {
        tokio::select! {
            () = self.output.notified() => Due::Output,
            _ = self.repair.tick() => Due::Repair,
        }
    }

    /// Signals on the output of each Terminal not watched yet. What such a Terminal printed
    /// before the subscription is read by the signal this raises.
    async fn watch(&mut self, daemon: &Daemon) {
        for info in daemon.terminals.list().await {
            if self.watching.contains(&info.id) {
                continue;
            }
            let Ok(mut stream) = daemon.terminals.subscribe_output(&info.id) else {
                continue;
            };
            self.watching.insert(info.id);
            let output = Arc::clone(&self.output);
            self.forwarders.spawn(async move {
                while stream.next().await.is_some() {
                    output.notify_one();
                }
            });
            self.output.notify_one();
        }
    }
}

/// How a step ended.
enum Ended {
    Done,
    Question { agent: String, text: String },
}

fn log(line: &str) {
    let _ = writeln!(io::stderr(), "rupd --ci: {line}");
}

fn fail(what: &str) -> io::Error {
    io::Error::other(what.to_owned())
}

fn git(args: &[&str]) -> io::Result<std::process::Output> {
    rpc::busy::command("git").args(args).output()
}

/// A key or hold id goes into a ref name; anything else could name another ref.
pub(crate) fn ref_safe(part: &str) -> bool {
    !part.is_empty()
        && part
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
        && !part.starts_with('.')
}

fn read_payload(run_key: &str) -> io::Result<CiPayload> {
    if !ref_safe(run_key) {
        return Err(fail("the run key is not a ref-safe name"));
    }
    let fetched = git(&[
        "fetch",
        "--no-tags",
        "--quiet",
        "origin",
        &format!("refs/roundup/inbox/{run_key}"),
    ])?;
    if !fetched.status.success() {
        return Err(fail("the inbox ref could not be fetched from origin"));
    }
    let shown = git(&["show", "FETCH_HEAD:payload.json"])?;
    if !shown.status.success() {
        return Err(fail("the inbox ref holds no payload.json"));
    }
    let payload: CiPayload = serde_json::from_slice(&shown.stdout)
        .map_err(|_| fail("the payload is not a CiPayload"))?;
    if payload.run_key != run_key
        || !ref_safe(&payload.hold)
        || payload
            .resume_of
            .as_deref()
            .is_some_and(|run| !ref_safe(run))
    {
        return Err(fail(
            "the payload names another run, an unsafe hold or an unsafe resume",
        ));
    }
    Ok(payload)
}

/// StopEndsRuns: `refs/roundup/stop/<hold>` on `origin` means no step runs.
fn stopped(hold: &str) -> io::Result<bool> {
    let listed = git(&[
        "ls-remote",
        "--exit-code",
        "origin",
        &format!("refs/roundup/stop/{hold}"),
    ])?;
    match listed.status.code() {
        Some(0) => Ok(true),
        Some(2) => Ok(false),
        _ => Err(fail("origin could not be asked for the stop ref")),
    }
}

/// HU16: moves what each Terminal printed since the last read into the outbox, raw. Nothing goes
/// to the job's stdout or stderr. `read` holds, per Terminal, the offset the next read starts at.
async fn tap(daemon: &Daemon, outbox: &mut Outbox, read: &mut BTreeMap<String, u64>) {
    for info in daemon.terminals.list().await {
        let after = read.get(&info.id).copied().unwrap_or(0);
        let params = CatchUpParams {
            id: info.id.clone(),
            incarnation: info.incarnation,
            after,
        };
        match daemon.terminals.catch_up(&params) {
            Ok(CatchUp::Contiguous { after, data, .. }) => {
                read.insert(info.id, after);
                if let Ok(bytes) = STANDARD.decode(data) {
                    let at = u64::try_from(provenance::now_ms()).unwrap_or(0);
                    outbox.terminal(info.owner.as_deref(), at, &bytes);
                }
            }
            Ok(CatchUp::Gap { from: resumes, .. }) => {
                read.insert(info.id, resumes);
                let at = u64::try_from(provenance::now_ms()).unwrap_or(0);
                outbox.terminal_gap(info.owner.as_deref(), at, after, resumes);
            }
            Err(_) => {}
        }
    }
}

/// HU35: reads each step Agent's `/` list from the runner's own session (HU34) and reports it when
/// it is the first non-empty one or differs from the last reported. `listed` holds, per Agent, the
/// list last reported.
async fn commands(
    daemon: &Daemon,
    outbox: &mut Outbox,
    agents: &std::collections::BTreeSet<String>,
    listed: &mut BTreeMap<String, Vec<contracts::agent::SessionCommand>>,
) {
    for agent in agents {
        let Ok(read) = call(daemon, "agent.commands", json!({ "id": agent })).await else {
            continue;
        };
        let Ok(read) = serde_json::from_value::<contracts::agent::SessionCommands>(read) else {
            continue;
        };
        let before = listed.get(agent);
        if before == Some(&read.commands) || (before.is_none() && read.commands.is_empty()) {
            continue;
        }
        listed.insert(agent.clone(), read.commands.clone());
        outbox.report(
            Some(agent),
            CiKind::Commands {
                commands: read.commands,
            },
        );
    }
}

async fn call(daemon: &Daemon, method: &str, params: Value) -> io::Result<Value> {
    let mut conn = Conn {
        attested: false,
        settings_granted: false,
        guest: None,
        actor: Actor::user(),
        peer: None,
        peer_key: None,
        events: tokio::sync::mpsc::unbounded_channel().0,
        output: None,
    };
    let request = json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params });
    let actor = conn.actor.clone();
    let reply = daemon
        .dispatch_parsed(&mut conn, request, Some(actor))
        .await
        .map_or(Ok(Value::Null), |frame| frame.into_value())
        .map_err(io::Error::other)?;
    if reply.get("error").is_some() {
        return Err(fail(&format!("{method} was refused")));
    }
    Ok(reply.get("result").cloned().unwrap_or(Value::Null))
}

/// The scratch Project holds the Todo, its comment thread and its Pads as the payload read them.
async fn seed(daemon: &Daemon, payload: &CiPayload) -> io::Result<u64> {
    let todo = call(
        daemon,
        "todo.create",
        json!({ "title": payload.todo.title, "body": payload.todo.body }),
    )
    .await?;
    let scratch = todo
        .get("id")
        .and_then(Value::as_u64)
        .ok_or_else(|| fail("todo.create gave no id"))?;
    for comment in &payload.todo.comments {
        let body = if comment.author == "you" {
            comment.body.clone()
        } else {
            format!("{}: {}", comment.author, comment.body)
        };
        call(
            daemon,
            "todo.comment",
            json!({ "id": scratch, "body": body }),
        )
        .await?;
    }
    for pad in &payload.pads {
        call(
            daemon,
            "pad.create",
            json!({ "name": pad.name, "text": pad.text }),
        )
        .await?;
    }
    Ok(scratch)
}

fn step_args(payload: &CiPayload, project: &Path, scratch_todo: u64) -> Value {
    json!({
        "runKey": payload.run_key,
        "hold": payload.hold,
        "step": payload.step,
        "branch": payload.branch,
        "retries": payload.retries,
        "answer": payload.answer,
        "settings": payload.settings,
        "project": project,
        "todo": { "id": scratch_todo, "payloadId": payload.todo.id, "change": payload.todo.change },
        "pads": payload.pads.iter().map(|pad| json!({ "name": pad.name, "revision": pad.revision })).collect::<Vec<_>>(),
    })
}

/// HU32: the Agent's turn ended; each note the user sent to the run goes to it as a Message,
/// once. True when it was given any, so its next turn is the step's end instead of this one.
async fn hand_over_notes(
    daemon: &Daemon,
    run_key: &str,
    delivered: &mut std::collections::BTreeSet<String>,
    agent: &str,
) -> bool {
    let given = notes::deliver(Path::new("."), run_key, delivered, |body| async move {
        call(
            daemon,
            "message.send",
            json!({ "to": agent, "kind": "note", "body": body }),
        )
        .await
        .map(drop)
    })
    .await;
    match given {
        Ok(count) => count > 0,
        Err(_) => {
            log("the run's notes could not be given, the step ends");
            false
        }
    }
}

/// HU20a: each step Agent's saved conversation goes to origin and is reported. A conversation
/// that cannot be saved costs only the resume from it, never the step.
fn save_conversations(
    daemon: &Daemon,
    outbox: &mut Outbox,
    agents: &std::collections::BTreeSet<String>,
) {
    for agent in agents {
        match daemon.agents.saved_conversation(agent) {
            Ok(Some((session, records))) => {
                if outbox.save_conversation(agent, &session, &records).is_err() {
                    log("a conversation could not be pushed");
                }
            }
            Ok(None) => {}
            Err(err) => log(&format!("a conversation could not be read {err:?}")),
        }
    }
}

/// HU20a: the conversations `resume_of` last saved, as (session, records).
fn fetch_conversations(resume_of: &str) -> io::Result<Vec<(String, Vec<u8>)>> {
    let pattern = format!("{}{resume_of}/*", outbox::CONVERSATIONS);
    let listed = git(&["ls-remote", "origin", &pattern])?;
    if !listed.status.success() {
        return Err(fail(
            "origin could not be asked for the saved conversations",
        ));
    }
    let mut found = Vec::new();
    for refname in String::from_utf8_lossy(&listed.stdout)
        .lines()
        .filter_map(|line| line.split_once('\t').map(|(_, name)| name.to_owned()))
    {
        if !git(&["fetch", "--no-tags", "--quiet", "origin", &refname])?
            .status
            .success()
        {
            return Err(fail("a saved conversation could not be fetched"));
        }
        let files = git(&["ls-tree", "--name-only", "FETCH_HEAD"])?;
        for file in String::from_utf8_lossy(&files.stdout).lines() {
            let Some(session) = file.strip_suffix(".jsonl") else {
                continue;
            };
            let shown = git(&["show", &format!("FETCH_HEAD:{file}")])?;
            if !shown.status.success() {
                return Err(fail("a saved conversation could not be read"));
            }
            found.push((session.to_owned(), shown.stdout));
        }
    }
    Ok(found)
}

/// HU20a: puts the conversations `resume_of` saved where the Adapter looks, brings each in as an
/// Agent of the scratch Project and continues it with `agent.resume`; the user's `answer`, when the
/// payload carries one, reaches each as a roundup Message (HU25).
async fn resume(
    daemon: &Daemon,
    project: &Path,
    resume_of: &str,
    answer: Option<&str>,
) -> io::Result<()> {
    let saved = fetch_conversations(resume_of)?;
    if saved.is_empty() {
        return Err(fail("the run to resume saved no conversation"));
    }
    for (session, records) in &saved {
        daemon
            .agents
            .place_conversation(project, session, records)
            .map_err(|_| fail("a saved conversation could not be put in place"))?;
    }
    let listed: contracts::project::ImportDiscovery = serde_json::from_value(
        call(daemon, "project.importDiscover", json!({ "period": "day" })).await?,
    )
    .map_err(|_| fail("project.importDiscover gave no list"))?;
    let selections: Vec<_> = listed
        .candidates
        .iter()
        .filter(|found| {
            saved
                .iter()
                .any(|(session, _)| found.source.contains(session))
        })
        .map(|found| json!({ "source": found.source, "revision": found.revision }))
        .collect();
    if selections.len() != saved.len() {
        return Err(fail(
            "a saved conversation was not found where the Adapter looks",
        ));
    }
    let imported: contracts::project::ImportResult = serde_json::from_value(
        call(
            daemon,
            "project.importCommit",
            json!({ "selections": selections }),
        )
        .await?,
    )
    .map_err(|_| fail("project.importCommit gave no result"))?;
    for outcome in imported.outcomes {
        let agent = outcome
            .agent
            .filter(|_| outcome.error.is_none())
            .ok_or_else(|| fail("a saved conversation could not be imported"))?;
        call(daemon, "agent.resume", json!({ "id": agent })).await?;
        if let Some(answer) = answer {
            let sent = json!({ "to": agent, "kind": "note", "body": answer });
            call(daemon, "message.send", sent).await?;
        }
    }
    Ok(())
}

/// Waits for the step's Agent to finish or to need the user, whichever comes first, and queues a
/// report for each effect on the way. The step's last report goes in last.
async fn wait_for_end(
    mut events: rpc::Live,
    daemon: &Daemon,
    payload: &CiPayload,
    scratch_todo: u64,
    outbox: &mut Outbox,
    read: &mut BTreeMap<String, u64>,
) -> io::Result<Ended> {
    let mut worked = std::collections::HashSet::new();
    let mut delivered = std::collections::BTreeSet::new();
    let mut agents = std::collections::BTreeSet::new();
    let mut pace = Pace::new();
    let mut listed = BTreeMap::new();
    loop {
        let due = outbox.due();
        let event = tokio::select! {
            event = events.recv() => event,
            due = pace.due() => {
                let _busy = rpc::busy::pass("ci_tap");
                if matches!(due, Due::Repair) {
                    pace.watch(daemon).await;
                }
                tap(daemon, outbox, read).await;
                commands(daemon, outbox, &agents, &mut listed).await;
                continue;
            }
            () = async {
                match due {
                    Some(at) => tokio::time::sleep_until(at).await,
                    None => std::future::pending().await,
                }
            } => {
                if outbox.push(false).is_err() {
                    log("the outbox push failed, it will be tried again");
                }
                continue;
            }
        };
        let event = match event {
            Ok(event) => event,
            Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => continue,
            Err(_) => return Err(fail("the event stream ended")),
        };
        match event.data {
            EventData::TerminalChanged => pace.watch(daemon).await,
            EventData::ExtensionProblem(_) => return Err(fail("the Extension reported a problem")),
            EventData::TodoUpdated(todo) if u64::from(todo.id) == scratch_todo => {
                outbox.report(
                    None,
                    CiKind::TodoWrite {
                        todo: payload.todo.id,
                        change: payload.todo.change,
                        title: todo.title,
                        body: todo.body,
                        done: todo.done,
                    },
                );
            }
            EventData::PadChanged(pad) => {
                let read = call(daemon, "pad.read", json!({ "name": pad.name })).await?;
                let read: contracts::pad::Pad =
                    serde_json::from_value(read).map_err(|_| fail("pad.read gave no Pad"))?;
                let revision = payload
                    .pads
                    .iter()
                    .find(|pad| pad.name == read.name)
                    .map(|pad| pad.revision);
                outbox.report(
                    None,
                    CiKind::PadWrite {
                        name: read.name,
                        revision,
                        text: read.text,
                    },
                );
            }
            EventData::AgentStatus(status) => {
                agents.insert(status.id.clone());
                outbox.report(
                    Some(&status.id),
                    CiKind::Status {
                        status_kind: status.status.kind,
                        label: status.status.label.clone(),
                    },
                );
                match status.status.kind {
                    Kind::NeedsYou => {
                        let text = status.status.label;
                        save_conversations(daemon, outbox, &agents);
                        outbox.report(
                            None,
                            CiKind::Question {
                                text: text.clone(),
                                choices: Vec::new(),
                            },
                        );
                        return Ok(Ended::Question {
                            agent: status.id,
                            text,
                        });
                    }
                    Kind::Error => return Err(fail("the Agent ended in error")),
                    Kind::Working => {
                        worked.insert(status.id);
                    }
                    Kind::Done => {
                        save_conversations(daemon, outbox, &agents);
                        outbox.report(None, CiKind::StepDone);
                        return Ok(Ended::Done);
                    }
                    Kind::Idle if worked.contains(&status.id) => {
                        if hand_over_notes(daemon, &payload.run_key, &mut delivered, &status.id)
                            .await
                        {
                            worked.remove(&status.id);
                        } else {
                            save_conversations(daemon, outbox, &agents);
                            outbox.report(None, CiKind::StepDone);
                            return Ok(Ended::Done);
                        }
                    }
                    Kind::Idle | Kind::Blocked => {}
                }
            }
            _ => {}
        }
    }
}

/// HU39b: the event's base (a `pull_request` run) wins over the payload's; with neither, nothing lands.
fn landing_base(event: Option<String>, payload: &CiPayload) -> Option<String> {
    event.or_else(|| payload.base.clone())
}

fn no_base_question() -> CiKind {
    CiKind::Question {
        text: "No base branch to land on: neither the run nor its payload names one. Which branch should it land on?".into(),
        choices: Vec::new(),
    }
}

/// HU39: a step that ended done lands its change through the Extension's `ci.land`, whose report
/// lines become outbox reports; the outbox adds the hold and the report id.
async fn land(
    daemon: &Daemon,
    name: &str,
    payload: &CiPayload,
    scratch_todo: u64,
    out: &Path,
    outbox: &mut Outbox,
    target: (Option<String>, Option<String>),
) {
    let (repo, base) = target;
    let Some(repo) = repo else {
        return;
    };
    let Some(base) = base else {
        outbox.report(None, no_base_question());
        return;
    };
    let Ok(cwd) = std::env::current_dir() else {
        return;
    };
    let title = call(daemon, "todo.get", json!({ "id": scratch_todo }))
        .await
        .ok()
        .and_then(|todo| todo.get("title").and_then(Value::as_str).map(str::to_owned))
        .unwrap_or_else(|| payload.todo.title.clone());
    let file = out.join(LAND_FILE);
    let args = json!({
        "cwd": cwd,
        "repo": repo,
        "base": base,
        "branch": payload.branch,
        "title": title,
        "body": "",
        "checks": payload.settings.get("checks").cloned().unwrap_or_else(|| json!([])),
        "out": file,
    });
    if !matches!(
        daemon.extensions.run_for_ci(name, LAND_ACTION, args).await,
        Some(Ok(()))
    ) {
        log("the Extension has no ci.land, nothing lands");
        return;
    }
    let Ok(text) = std::fs::read_to_string(&file) else {
        return;
    };
    for line in text.lines() {
        if let Ok(kind) = serde_json::from_str::<CiKind>(line) {
            outbox.report(None, kind);
        }
    }
}

fn record(out: &Path, payload: &CiPayload, ended: Result<&Ended, ()>) -> io::Result<()> {
    let outcome = match ended {
        Ok(Ended::Done) => json!({ "outcome": "done" }),
        Ok(Ended::Question { agent, text }) => {
            json!({ "outcome": "question", "agent": agent, "question": text })
        }
        Err(()) => json!({ "outcome": "error" }),
    };
    let mut body = json!({ "runKey": payload.run_key, "hold": payload.hold, "step": payload.step });
    if let (Some(body), Some(outcome)) = (body.as_object_mut(), outcome.as_object()) {
        body.extend(outcome.clone());
    }
    std::fs::write(out.join("outcome.json"), serde_json::to_vec(&body)?)
}

/// HU71: the folder of the bundled Extension `name`, in the roundup checkout the runner built rupd
/// from (`$RUNNER_TEMP/roundup`).
fn bundled(name: &str, runner_temp: Option<&Path>) -> io::Result<PathBuf> {
    let plain = !name.is_empty() && !name.contains(['/', '\\']) && !name.starts_with('.');
    let checkout = runner_temp.map(|temp| temp.join("roundup"));
    checkout
        .filter(|_| plain)
        .map(|checkout| checkout.join("extensions").join(name))
        .filter(|dir| dir.join("rup-extension.json").is_file())
        .ok_or_else(|| fail(&format!("the Extension {name} is not bundled with roundup")))?
        .canonicalize()
}

/// Runs the step `run_key` names. The scratch Project and `outcome.json` live in `out`.
pub async fn run(run_key: &str, out: &Path) -> io::Result<()> {
    log(&format!("run {run_key}"));
    let payload = read_payload(run_key)?;
    if stopped(&payload.hold)? {
        log("stop ref present, no step runs");
        return Ok(());
    }
    log(&format!("step {}", payload.step));
    std::fs::create_dir_all(out)?;
    let project = out.join("project");
    let home = out.join("home");
    let extensions = home.join(".roundup/extensions");
    std::fs::create_dir_all(&project)?;
    std::fs::create_dir_all(&extensions)?;

    let name = payload.extension.name.clone();
    let mut observers = Observers::from_env();
    let dir = bundled(&name, observers.ci_runner_temp.as_deref())?;
    std::os::unix::fs::symlink(&dir, extensions.join(&name))?;

    let run_id = observers.ci_run_id.take();
    let (repo, base) = (
        observers.ci_repo.take(),
        landing_base(observers.ci_base.take(), &payload),
    );
    observers.home = Some(home);
    let (daemon, watchers) = Daemon::open_observed(&project, &out.join("data"), observers)
        .map_err(|err| fail(&format!("the scratch Project did not open: {err}")))?;
    daemon
        .extensions
        .keep_on(&daemon, &name, true)
        .map_err(|_| fail("the Extension could not be turned on"))?;
    daemon
        .extensions
        .grant_for_ci(&extensions.join(&name), &payload.extension.grants)
        .map_err(|_| fail("the Extension could not be approved"))?;
    let scratch_todo = seed(&daemon, &payload).await?;

    let socket = rpc::socket_path()?;
    if let Some(dir) = socket.parent() {
        std::fs::create_dir_all(dir)?;
    }
    if socket.exists() && UnixStream::connect(&socket).await.is_err() {
        std::fs::remove_file(&socket)?;
    }
    let listener = UnixListener::bind(&socket)?;
    let daemon = Arc::new(daemon);
    let events = daemon.subscribe().0;
    let serving = tokio::spawn(crate::serve(listener, Arc::clone(&daemon), watchers));
    // A8473b: the step's hooks only write the Spool; this applies it.
    tokio::spawn(crate::drain::run(rpc::spool::root()?, socket.clone()));

    let mut outbox = Outbox::new(&payload, run_id, std::env::current_dir()?);
    let mut read = BTreeMap::new();
    let args = step_args(&payload, &project, scratch_todo);
    let ended = if let Some(resume_of) = &payload.resume_of {
        match resume(&daemon, &project, resume_of, payload.answer.as_deref()).await {
            Ok(()) => {
                wait_for_end(
                    events,
                    &daemon,
                    &payload,
                    scratch_todo,
                    &mut outbox,
                    &mut read,
                )
                .await
            }
            Err(err) => Err(err),
        }
    } else {
        let started = tokio::time::timeout(LOAD_BOUND, async {
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            loop {
                tick.tick().await;
                if let Some(ran) = daemon
                    .extensions
                    .run_for_ci(&name, STEP_ACTION, args.clone())
                    .await
                {
                    return ran;
                }
            }
        })
        .await;
        match started {
            Ok(Ok(())) => {
                wait_for_end(
                    events,
                    &daemon,
                    &payload,
                    scratch_todo,
                    &mut outbox,
                    &mut read,
                )
                .await
            }
            Ok(Err(_)) => Err(fail("the Extension's step failed")),
            Err(_) => Err(fail("the Extension did not load")),
        }
    };
    tap(&daemon, &mut outbox, &mut read).await;
    if matches!(ended, Ok(Ended::Done)) {
        land(
            &daemon,
            &name,
            &payload,
            scratch_todo,
            out,
            &mut outbox,
            (repo, base),
        )
        .await;
    }
    let pushed = outbox.push(true);
    record(out, &payload, ended.as_ref().map_err(|_| ()))?;
    let stopping = daemon.stop_terminals().await.map_err(io::Error::other);
    serving.abort();
    let _ = std::fs::remove_file(&socket);
    match &ended {
        Ok(Ended::Done) => log("step done"),
        Ok(Ended::Question { .. }) => log("step ended on a question"),
        Err(_) => {}
    }
    ended.map(drop).and(stopping).and(pushed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::ci::{CiExtension, CiTodo};

    fn payload(base: Option<&str>) -> CiPayload {
        CiPayload {
            run_key: "k".into(),
            hold: "h".into(),
            todo: CiTodo {
                id: 1,
                title: "t".into(),
                body: String::new(),
                comments: vec![],
                change: 1,
            },
            pads: vec![],
            step: "s".into(),
            branch: "b".into(),
            extension: CiExtension {
                dir: String::new(),
                name: "x".into(),
                grants: vec![],
            },
            settings: Value::Null,
            retries: 0,
            answer: None,
            resume_of: None,
            base: base.map(str::to_owned),
        }
    }

    #[tokio::test(start_paused = true)]
    async fn ic8900g_a_running_ci_step_reads_on_an_output_change() {
        let mut pace = Pace::new();
        let mut reads = 0;
        let end = tokio::time::Instant::now() + Duration::from_secs(60);
        while let Ok(_due) = tokio::time::timeout_at(end, pace.due()).await {
            reads += 1;
        }
        assert!(reads <= 12, "{reads} reads in 60 s");

        pace.output.notify_one();
        let printed = tokio::time::Instant::now();
        assert!(matches!(pace.due().await, Due::Output));
        assert!(printed.elapsed() < Duration::from_millis(500));
    }

    #[test]
    fn hu39b_the_landing_base_is_the_payloads_when_the_event_has_none() {
        assert_eq!(
            landing_base(None, &payload(Some("develop"))).as_deref(),
            Some("develop")
        );
    }

    #[test]
    fn hu39b_a_pull_request_event_base_wins() {
        assert_eq!(
            landing_base(Some("release".into()), &payload(Some("develop"))).as_deref(),
            Some("release")
        );
    }

    #[test]
    fn hu39b_no_base_asks_instead_of_landing_on_main() {
        assert_eq!(landing_base(None, &payload(None)), None);
        let CiKind::Question { text, .. } = no_base_question() else {
            panic!("not a question");
        };
        assert!(text.contains("No base branch"));
    }
}
