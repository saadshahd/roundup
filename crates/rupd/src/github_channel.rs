use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::PathBuf;
use std::time::Duration;

use contracts::agent::Place;
use contracts::ci::{CiKind, CiReport};
use contracts::{Actor, EventData, Kind};
use rpc::{Ctx, RpcError};
use rusqlite::OptionalExtension;
use serde::Deserialize;
use todos::{Lease, Reports, Writer};

use crate::data::{read_mark, write_mark};
use crate::github;

pub const EVERY: Duration = Duration::from_secs(5);

const RUNS: &str = "refs/roundup/runs/";
const READ: &str = "refs/roundup/read/";
const FILE: &str = "reports.jsonl";

#[derive(Deserialize)]
struct Listed {
    r#ref: String,
    object: Object,
}

#[derive(Deserialize)]
struct Object {
    sha: String,
}

pub struct Channel {
    dir: PathBuf,
    gh: OsString,
    every: Duration,
    etags: BTreeMap<String, String>,
    open: BTreeSet<String>,
    closed: BTreeSet<String>,
    seen_holds: BTreeSet<String>,
    applied_sha: BTreeMap<String, String>,
    applied_seq: BTreeMap<String, u64>,
    unfinished: BTreeSet<String>,
}

fn last(kind: &CiKind) -> bool {
    matches!(
        kind,
        CiKind::Question { .. } | CiKind::Landed | CiKind::Capped
    )
}

fn seq(report: &CiReport) -> u64 {
    report
        .report
        .rsplit(':')
        .next()
        .and_then(|n| n.parse().ok())
        .unwrap_or(0)
}

pub(crate) async fn git(
    dir: &std::path::Path,
    args: &[&str],
    input: Option<&str>,
) -> Result<String, RpcError> {
    use tokio::io::AsyncWriteExt;
    let mut child = rpc::busy::async_command("git")
        .args(args)
        .current_dir(dir)
        .stdin(if input.is_some() {
            std::process::Stdio::piped()
        } else {
            std::process::Stdio::null()
        })
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .kill_on_drop(true)
        .spawn()
        .map_err(|err| RpcError::internal(format!("git could not run: {err}")))?;
    if let (Some(text), Some(mut pipe)) = (input, child.stdin.take()) {
        let _ = pipe.write_all(text.as_bytes()).await;
    }
    let out = child
        .wait_with_output()
        .await
        .map_err(|err| RpcError::internal(format!("git could not run: {err}")))?;
    if !out.status.success() {
        return Err(RpcError::internal(format!(
            "git {} failed",
            args.first().copied().unwrap_or("")
        )));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

impl Channel {
    pub fn with_gh(dir: PathBuf, gh: OsString, every: Duration) -> Self {
        Self {
            dir,
            gh,
            every,
            etags: BTreeMap::new(),
            open: BTreeSet::new(),
            closed: BTreeSet::new(),
            seen_holds: BTreeSet::new(),
            applied_sha: BTreeMap::new(),
            applied_seq: BTreeMap::new(),
            unfinished: BTreeSet::new(),
        }
    }

    pub fn watch(&mut self, hold: &str) {
        self.seen_holds.remove(hold);
        self.unfinished.insert(hold.to_owned());
    }

    pub fn ended(&mut self, hold: &str) {
        self.unfinished.remove(hold);
    }

    pub fn unfinished(&self) -> bool {
        !self.unfinished.is_empty()
    }

    pub async fn run<F, Fut>(&mut self, apply: &mut F) -> Result<(), RpcError>
    where
        F: FnMut(CiReport) -> Fut,
        Fut: Future<Output = Result<(), RpcError>>,
    {
        let mut failed = self.poll(apply).await.err();
        let mut ticks =
            tokio::time::interval_at(tokio::time::Instant::now() + self.every, self.every);
        ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        while self.unfinished() {
            ticks.tick().await;
            let _busy = rpc::busy::pass("github_poll");
            if let Err(err) = self.poll(apply).await {
                failed.get_or_insert(err);
            }
        }
        failed.map_or(Ok(()), Err)
    }

    fn targets(&self) -> Vec<String> {
        let known = self.unfinished.iter().all(|h| self.seen_holds.contains(h));
        if !known || self.open.is_empty() {
            return vec![String::new()];
        }
        let keys: BTreeSet<&str> = self
            .open
            .iter()
            .filter_map(|r| r.strip_prefix(RUNS)?.split('/').next())
            .collect();
        keys.into_iter().map(|k| format!("{k}/")).collect()
    }

    pub async fn poll<F, Fut>(&mut self, apply: &mut F) -> Result<(), RpcError>
    where
        F: FnMut(CiReport) -> Fut,
        Fut: Future<Output = Result<(), RpcError>>,
    {
        let mut listed: Vec<Listed> = Vec::new();
        let mut fresh: Vec<(String, String)> = Vec::new();
        for target in self.targets() {
            let mut args = vec![
                "api".to_owned(),
                "-i".to_owned(),
                format!("repos/{{owner}}/{{repo}}/git/matching-refs/roundup/runs/{target}"),
            ];
            if let Some(etag) = self.etags.get(&target) {
                args.extend(["-H".to_owned(), format!("If-None-Match: {etag}")]);
            }
            let args: Vec<&str> = args.iter().map(String::as_str).collect();
            let text = match github::run_paused(&self.gh, &self.dir, &args, None).await {
                Ok(text) => text,
                Err(err) if err.message.contains("304") => continue,
                Err(err) => return Err(err),
            };
            let (_, etag, body) = agents::split_response(&text);
            let part: Vec<Listed> = serde_json::from_str(body)
                .map_err(|_| RpcError::internal("gh printed a ref list that is not JSON"))?;
            listed.extend(part);
            if let Some(etag) = etag {
                fresh.push((target, etag));
            }
        }
        let changed: Vec<&Listed> = listed
            .iter()
            .filter(|l| self.applied_sha.get(&l.r#ref) != Some(&l.object.sha))
            .collect();
        let keys: BTreeSet<&str> = changed
            .iter()
            .filter_map(|l| l.r#ref.strip_prefix(RUNS)?.split('/').next())
            .collect();
        if !keys.is_empty() {
            let mut args = vec!["fetch", "--no-tags", "--quiet", "origin"];
            let specs: Vec<String> = keys
                .iter()
                .map(|key| format!("+{RUNS}{key}/*:{READ}{key}/*"))
                .collect();
            args.extend(specs.iter().map(String::as_str));
            git(&self.dir, &args, None).await?;
        }
        for l in changed {
            let local = l.r#ref.replacen(RUNS, READ, 1);
            self.apply_ref(&local, &l.r#ref, apply).await?;
            self.applied_sha
                .insert(l.r#ref.clone(), l.object.sha.clone());
        }
        self.etags.extend(fresh);
        Ok(())
    }

    async fn apply_ref<F, Fut>(
        &mut self,
        local: &str,
        remote: &str,
        apply: &mut F,
    ) -> Result<(), RpcError>
    where
        F: FnMut(CiReport) -> Fut,
        Fut: Future<Output = Result<(), RpcError>>,
    {
        let text = git(&self.dir, &["show", &format!("{local}:{FILE}")], None).await?;
        let mut reports: Vec<CiReport> = text
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        reports.sort_by_key(seq);
        for report in reports {
            let done = self.applied_seq.get(remote).copied().unwrap_or(0);
            if seq(&report) <= done {
                continue;
            }
            apply(report.clone()).await?;
            self.applied_seq.insert(remote.to_owned(), seq(&report));
            self.seen_holds.insert(report.hold.clone());
            if last(&report.kind) {
                self.unfinished.remove(&report.hold);
                self.open.remove(remote);
                self.closed.insert(remote.to_owned());
            }
        }
        if !self.closed.contains(remote) {
            self.open.insert(remote.to_owned());
        }
        Ok(())
    }
}

pub struct Shown {
    pub holder: Actor,
    pub agent: String,
    pub hold: String,
    pub todo: u32,
    pub place: Place,
    pub status: Option<(Kind, String)>,
    pub terminal: Option<Vec<u8>>,
    pub commands: Option<Vec<contracts::agent::SessionCommand>>,
}

#[async_trait::async_trait]
pub trait CiRail: Sync {
    async fn show(&self, ctx: &Ctx, shown: &Shown) -> Result<(), RpcError>;
}

pub async fn apply(
    reports: &Reports,
    rail: &dyn CiRail,
    ctx: &Ctx,
    todo: u32,
    report: &CiReport,
) -> Result<(), RpcError> {
    let agent = report
        .report
        .rsplit_once(':')
        .map_or("", |(agent, _)| agent);
    let n = seq(report);
    let mut pads = Vec::new();
    let shown = reports.atomically(ctx, |w| {
        if n <= read_mark(w.db(), agent)? {
            return Ok(None);
        }
        if let Some(run) = &report.run {
            crate::github_send::note_run(
                w.db(),
                report.report.split('/').next().unwrap_or(""),
                run,
            )?;
        }
        let shown = if w.exists(todo)? {
            apply_to(w, &ctx.actor, todo, report, &mut pads)?
        } else {
            None
        };
        write_mark(w.db(), agent, n)?;
        shown
            .map(|holder| shown_of(w.db(), holder, agent, todo, report))
            .transpose()
    })?;
    if let Some(shown) = shown {
        rail.show(ctx, &shown).await?;
    }
    for name in pads {
        ctx.touch(contracts::Verb::Wrote, &format!("pad:{name}"))?;
        ctx.emit(EventData::PadChanged(contracts::pad::PadName { name }));
    }
    Ok(())
}

fn apply_to(
    w: &mut Writer<'_>,
    poster: &Actor,
    todo: u32,
    report: &CiReport,
    pads: &mut Vec<String>,
) -> Result<Option<Actor>, todos::Error> {
    let Some(lease) = w
        .lease(todo)?
        .filter(|lease| lease.hold.to_string() == report.hold)
    else {
        if let Some(text) = thread_text(&report.kind) {
            w.say(todo, poster, &text)?;
        }
        return Ok(None);
    };
    w.renew(todo)?;
    match &report.kind {
        CiKind::TodoWrite {
            todo: target,
            change,
            title,
            body,
            done,
        } => {
            if w.exists(*target)? && u64::from(w.change(*target)?) == *change {
                w.write(*target, title, body, *done)?;
            } else if let Some(text) = thread_text(&report.kind) {
                w.say(todo, poster, &text)?;
            }
        }
        CiKind::PadWrite {
            name,
            revision,
            text,
        } => {
            let now = pads::source(w.db(), name)?.map(|source| source.pad.revision);
            if now.is_some() && now == *revision && !pads::files_on(w.db())? {
                pads::set_text_in(w.db(), name, text, provenance::now_ms().max(0), poster)?;
                pads.push(name.clone());
            } else if let Some(text) = thread_text(&report.kind) {
                w.say(todo, poster, &text)?;
            }
        }
        CiKind::Question { text, choices } => w.ask(&lease, text, choices)?,
        CiKind::Capped => w.hand_to_user(todo)?,
        CiKind::Landed => w.finish(todo)?,
        CiKind::Ready { change } => w.tell_ready(&lease, change),
        CiKind::Status { .. }
        | CiKind::BranchPushed { .. }
        | CiKind::ConversationSaved { .. }
        | CiKind::StepDone
        | CiKind::Terminal { .. }
        | CiKind::TerminalGap { .. }
        | CiKind::Commands { .. } => {}
    }
    Ok(Some(lease.holder))
}

fn shown_of(
    db: &rusqlite::Connection,
    holder: Actor,
    agent: &str,
    todo: u32,
    report: &CiReport,
) -> Result<Shown, todos::Error> {
    let run_key = report.report.split('/').next().unwrap_or("");
    let (repo, branch, run): (String, String, Option<String>) = db
        .query_row(
            "SELECT repo, branch, run_id FROM ci_run WHERE run_key = ?1",
            [run_key],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?
        .unwrap_or_default();
    let status = match &report.kind {
        CiKind::Status { status_kind, label } => Some((*status_kind, label.clone())),
        _ => None,
    };
    let terminal = match &report.kind {
        CiKind::Terminal { bytes, .. } => {
            base64::Engine::decode(&base64::engine::general_purpose::STANDARD, bytes).ok()
        }
        _ => None,
    };
    let commands = match &report.kind {
        CiKind::Commands { commands } => Some(commands.clone()),
        _ => None,
    };
    Ok(Shown {
        holder,
        agent: agent.to_owned(),
        hold: report.hold.clone(),
        todo,
        place: Place::GithubCi {
            repo,
            run: report.run.clone().or(run).unwrap_or_default(),
            branch,
        },
        status,
        terminal,
        commands,
    })
}

fn thread_text(kind: &CiKind) -> Option<String> {
    match kind {
        CiKind::Status { label, .. } => Some(label.clone()),
        CiKind::TodoWrite {
            todo, title, body, ..
        } => Some(format!("Todo {todo}: {title}\n{body}")),
        CiKind::PadWrite { name, text, .. } => Some(format!("Pad {name}:\n{text}")),
        CiKind::Question { text, .. } => Some(text.clone()),
        _ => None,
    }
}

pub async fn read_before_lapse(
    channel: &mut Channel,
    reports: &Reports,
    rail: &dyn CiRail,
    ctx: &Ctx,
    due: &[Lease],
) -> Result<(), RpcError> {
    let todos: BTreeMap<String, u32> = due
        .iter()
        .map(|lease| (lease.hold.to_string(), lease.todo))
        .collect();
    let todos = &todos;
    channel
        .poll(&mut |report: CiReport| async move {
            match todos.get(&report.hold) {
                Some(todo) => apply(reports, rail, ctx, *todo, &report).await,
                None => Ok(()),
            }
        })
        .await
}
