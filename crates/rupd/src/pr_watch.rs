use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use agents::ci_loopback::{self, Attempts, End, Gap, Merge, Outcome, PrReader, Read, Step};
use agents::github_wait::GithubWait;
use contracts::agent::PrNeed;
use contracts::extension::{FailedCheck, PrReport, PrStanding};
use contracts::{Actor, ActorKind, EventData, Kind};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::digest::Reader;
use rpc::RpcError;

pub(crate) const EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Watch {
    pub(crate) number: u32,
    pub(crate) owner: Option<String>,
    door: Option<String>,
    state: Option<PrNeed>,
    head: Option<String>,
    #[serde(default)]
    attempts: Attempts,
    #[serde(default)]
    heard: BTreeMap<u32, String>,
    #[serde(skip, default = "yes")]
    pending: bool,
}

fn yes() -> bool {
    true
}

pub(crate) struct PrWatches {
    reader: Arc<PrReader>,
    path: PathBuf,
    rows: Mutex<Vec<Watch>>,
    changed: Notify,
}

impl PrWatches {
    pub(crate) fn open(path: PathBuf) -> Self {
        let rows = std::fs::read_to_string(&path)
            .ok()
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_default();
        Self {
            reader: Arc::default(),
            path,
            rows: Mutex::new(rows),
            changed: Notify::new(),
        }
    }

    fn save(&self, rows: &[Watch]) {
        let written = serde_json::to_vec(rows)
            .map_err(std::io::Error::other)
            .and_then(|bytes| {
                let tmp = self.path.with_extension("tmp");
                std::fs::write(&tmp, bytes)?;
                std::fs::rename(&tmp, &self.path)
            });
        if let Err(err) = written {
            log::warn!("rupd: pr watches not saved: {err}");
        }
    }

    pub(crate) fn watching(&self, number: u32, owner: &str, door: Option<String>) {
        self.add(number, Some(owner.to_owned()), door);
    }

    pub(crate) fn watching_todo(&self, number: u32) {
        self.add(number, None, None);
    }

    fn add(&self, number: u32, owner: Option<String>, door: Option<String>) {
        let mut rows = self.rows.lock();
        if let Some(row) = rows.iter_mut().find(|row| row.number == number) {
            if row.owner.is_none() && owner.is_some() {
                row.owner = owner;
                row.door = door;
                self.save(&rows);
            }
            return;
        }
        rows.push(Watch {
            number,
            owner,
            door,
            state: None,
            head: None,
            attempts: Attempts::default(),
            heard: BTreeMap::new(),
            pending: true,
        });
        self.save(&rows);
        drop(rows);
        self.changed.notify_one();
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub(crate) async fn report_now(
        &self,
        project: &Path,
        (wait, now): (Arc<GithubWait>, u64),
        number: u32,
    ) -> Option<PrReport> {
        let (reader, gh, dir) = (
            Arc::clone(&self.reader),
            PathBuf::from(crate::github::program()),
            project.to_owned(),
        );
        let read = tokio::task::spawn_blocking(move || {
            reader.read(&wait, &gh, &dir, u64::from(number), now, true)
        })
        .await
        .ok()?;
        read.ok().flatten().map(|read| report(number, &read))
    }

    pub(crate) fn unhear(&self, todos: &[u32]) {
        let mut rows = self.rows.lock();
        for row in rows.iter_mut() {
            row.heard.retain(|todo, _| !todos.contains(todo));
        }
        self.save(&rows);
        drop(rows);
        self.changed.notify_one();
    }

    pub(crate) fn recheck(&self) {
        self.changed.notify_one();
    }

    pub(crate) fn all(&self) -> Vec<Watch> {
        self.rows.lock().clone()
    }

    fn hand_off(&self, gone: impl Fn(&str) -> bool) {
        let mut rows = self.rows.lock();
        let mut moved = false;
        for row in rows.iter_mut() {
            let Some(owner) = row.owner.as_deref().filter(|owner| gone(owner)) else {
                continue;
            };
            if row.door.as_deref() != Some(owner) {
                row.owner = row.door.clone();
                moved = true;
            }
        }
        if moved {
            self.save(&rows);
        }
    }

    fn needs(&self) -> BTreeMap<String, (PrNeed, u32)> {
        let mut needs = BTreeMap::new();
        for row in self.rows.lock().iter() {
            if let (Some(owner), Some(state)) = (&row.owner, row.state) {
                needs.entry(owner.clone()).or_insert((state, row.number));
            }
        }
        needs
    }
}

fn note(number: u32, need: PrNeed) -> String {
    match need {
        PrNeed::Conflicts => format!("PR #{number} conflicts with main."),
        PrNeed::Behind => format!("PR #{number} is behind main."),
        PrNeed::CheckFailed => format!("PR #{number}: check failed"),
    }
}

fn escalation(number: u32, owner: &str, heads: &[String]) -> String {
    let short: Vec<String> = heads
        .iter()
        .map(|head| head.chars().take(7).collect())
        .collect();
    format!(
        "PR #{number}: required checks failed on {} heads ({}); {owner} gets no more check notes until you steer it.",
        heads.len(),
        short.join(", ")
    )
}

struct Due {
    number: u32,
    owner: Option<String>,
    need: PrNeed,
    head: String,
    body: Option<String>,
    attempts: Option<Attempts>,
    escalate: Option<(String, String)>,
}

type Reads = Vec<(u32, Result<Option<Read>, Gap>)>;
type Linked = BTreeMap<u32, Vec<u32>>;

pub(crate) struct Hear {
    pub(crate) todo: u32,
    pub(crate) report: PrReport,
}

fn standing(read: &Read) -> PrStanding {
    match (&read.end, read.draft, read.merge, &read.checks.failed) {
        (Some(End::Merged(_)), ..) => PrStanding::Merged,
        (Some(End::Closed), ..) => PrStanding::Closed,
        (_, true, ..) => PrStanding::Waiting,
        (_, _, Merge::Conflicts, _) => PrStanding::Conflicts,
        (_, _, Merge::Behind, _) => PrStanding::Behind,
        (_, _, _, failed) if !failed.is_empty() => PrStanding::Failed,
        _ if !read.reviews.changes.is_empty() => PrStanding::Changes,
        _ => PrStanding::Waiting,
    }
}

fn report(number: u32, read: &Read) -> PrReport {
    PrReport {
        number,
        head: read.head.clone(),
        state: standing(read),
        approved: read.reviews.approved,
        passed: read.checks.passed.clone(),
        failed: read
            .checks
            .failed
            .iter()
            .map(|failed| FailedCheck {
                name: failed.name.clone(),
                link: failed.url.clone(),
            })
            .collect(),
        running: read.checks.running.clone(),
        changes: read.reviews.changes.clone(),
        merged_at: match &read.end {
            Some(End::Merged(at)) => Some(at.clone()),
            _ => None,
        },
    }
}

fn heard_key(report: &PrReport) -> String {
    let failed: Vec<&str> = report.failed.iter().map(|f| f.name.as_str()).collect();
    format!(
        "{:?}|{}|{}|{}",
        report.state,
        report.head,
        report.approved,
        failed.join(",")
    )
}

impl PrWatches {
    fn apply(&self, reads: &Reads, linked: &Linked) -> (Vec<Due>, Vec<Hear>) {
        let mut rows = self.rows.lock();
        rows.retain(|row| {
            !reads
                .iter()
                .any(|(number, read)| *number == row.number && matches!(read, Ok(None)))
        });
        let mut due = Vec::new();
        let mut hears = Vec::new();
        for row in rows.iter_mut() {
            let Some(Ok(Some(read))) = reads
                .iter()
                .find(|(number, _)| *number == row.number)
                .map(|(_, read)| read)
            else {
                continue;
            };
            row.pending = read.pending;
            let todos = linked.get(&row.number).map_or(&[][..], Vec::as_slice);
            let said = report(row.number, read);
            let key = heard_key(&said);
            row.heard.retain(|todo, _| todos.contains(todo));
            for todo in todos {
                if row.heard.get(todo) != Some(&key) {
                    row.heard.insert(*todo, key.clone());
                    hears.push(Hear {
                        todo: *todo,
                        report: said.clone(),
                    });
                }
            }
            if read.end.is_some() {
                row.pending = false;
                continue;
            }
            if read.draft {
                continue;
            }
            let need = match read.merge {
                Merge::Conflicts => Some(PrNeed::Conflicts),
                Merge::Behind => Some(PrNeed::Behind),
                Merge::Unknown if matches!(row.state, Some(PrNeed::Conflicts | PrNeed::Behind)) => {
                    continue;
                }
                Merge::Unknown | Merge::Clear => None,
            };
            if let Some(need) = need {
                if row.state != Some(need) || row.head.as_deref() != Some(read.head.as_str()) {
                    due.push(Due {
                        number: row.number,
                        owner: row.owner.clone(),
                        need,
                        head: read.head.clone(),
                        body: Some(note(row.number, need)),
                        attempts: None,
                        escalate: None,
                    });
                }
                continue;
            }
            match &read.outcome {
                Some(Outcome::Failed(failed)) => {
                    let mut attempts = row.attempts.clone();
                    let (body, escalate) = match attempts.failing(&read.head) {
                        Step::Quiet => continue,
                        Step::Route => (
                            Some(ci_loopback::note(u64::from(row.number), &read.head, failed)),
                            None,
                        ),
                        Step::Cap(heads) => {
                            let owner = row.owner.clone().unwrap_or_default();
                            let to = row
                                .door
                                .clone()
                                .filter(|door| *door != owner && !door.is_empty());
                            (
                                None,
                                to.map(|to| (to, escalation(row.number, &owner, &heads))),
                            )
                        }
                    };
                    due.push(Due {
                        number: row.number,
                        owner: row.owner.clone(),
                        need: PrNeed::CheckFailed,
                        head: read.head.clone(),
                        body,
                        attempts: Some(attempts),
                        escalate,
                    });
                }
                Some(Outcome::Green) => {
                    row.attempts.reset();
                    row.state = None;
                }
                _ => {
                    if !row.attempts.capped() {
                        row.state = None;
                    }
                }
            }
        }
        rows.retain(|row| {
            let ended = reads.iter().any(|(number, read)| {
                *number == row.number && matches!(read, Ok(Some(read)) if read.end.is_some())
            });
            let todos = linked
                .get(&row.number)
                .is_some_and(|todos| !todos.is_empty());
            if ended {
                todos && row.owner.is_none()
            } else {
                row.owner.is_some() || todos
            }
        });
        self.save(&rows);
        (due, hears)
    }

    fn noted(&self, due: &Due) {
        let mut rows = self.rows.lock();
        if let Some(row) = rows.iter_mut().find(|row| row.number == due.number) {
            row.state = Some(due.need);
            row.head = Some(due.head.clone());
            if let Some(attempts) = &due.attempts {
                row.attempts = attempts.clone();
            }
        }
        self.save(&rows);
    }

    fn reset(&self, owner: &str) -> bool {
        let mut rows = self.rows.lock();
        let mut moved = false;
        for row in rows
            .iter_mut()
            .filter(|row| row.owner.as_deref() == Some(owner))
        {
            if row.attempts.capped() {
                row.state = None;
                moved = true;
            }
            row.attempts.reset();
        }
        if moved {
            self.save(&rows);
        }
        moved
    }

    fn capped(&self, owner: &str) -> bool {
        self.rows
            .lock()
            .iter()
            .any(|row| row.owner.as_deref() == Some(owner) && row.attempts.capped())
    }

    fn owns(&self, owner: &str) -> bool {
        self.rows
            .lock()
            .iter()
            .any(|row| row.owner.as_deref() == Some(owner))
    }

    fn waiting(&self) -> bool {
        self.rows.lock().iter().any(|row| row.pending)
    }
}

#[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
async fn read(watches: &PrWatches, project: &Path, host: &dyn Host, linked: &Linked) -> Reads {
    let gh = PathBuf::from(crate::github::program());
    let mut reads = Vec::new();
    for row in watches.all() {
        let (reader, gh, dir) = (Arc::clone(&watches.reader), gh.clone(), project.to_owned());
        let number = row.number;
        let reviews = linked.get(&number).is_some_and(|todos| !todos.is_empty());
        let (wait, now) = host.github_wait();
        let read = tokio::task::spawn_blocking(move || {
            reader.read(&wait, &gh, &dir, u64::from(number), now, reviews)
        })
        .await
        .unwrap_or(Err(Gap::ReadFailed));
        if let Err(gap) = &read
            && !matches!(gap, Gap::Paused | Gap::Waiting | Gap::Limited(_))
        {
            log::debug!("rupd: pr watch read failed: {gap:?}");
        }
        reads.push((number, read));
    }
    reads
}

#[async_trait::async_trait]
pub(crate) trait Host: Send + Sync {
    async fn note(&self, to: &str, body: &str) -> Result<(), RpcError>;
    fn keep(&self, needs: BTreeMap<String, (PrNeed, u32)>);
    fn agent_ids(&self) -> Option<Vec<String>>;
    fn worktree_prs(&self) -> Vec<(String, u64)>;
    fn door_of(&self, owner: &str) -> Option<String>;
    fn github_wait(&self) -> (Arc<GithubWait>, u64);
    fn open_prs(&self) -> Vec<u32>;
    fn linked(&self, number: u32) -> Vec<u32>;
    fn extension_holds(&self, number: u32) -> bool;
    async fn hear(&self, hear: &Hear);
}

pub(crate) struct Live {
    pub(crate) reader: Reader,
    pub(crate) agents: Arc<agents::Agents>,
    pub(crate) todos: Arc<todos::Todos>,
    pub(crate) me: Arc<std::sync::OnceLock<std::sync::Weak<crate::Daemon>>>,
}

#[async_trait::async_trait]
impl Host for Live {
    async fn note(&self, to: &str, body: &str) -> Result<(), RpcError> {
        self.reader
            .call::<contracts::message::Message>(
                "message",
                "message.send",
                json!({"to": to, "kind": "note", "body": body}),
                Actor::daemon(),
            )
            .await
            .map(drop)
    }

    fn github_wait(&self) -> (Arc<GithubWait>, u64) {
        self.agents.github_wait()
    }

    fn keep(&self, needs: BTreeMap<String, (PrNeed, u32)>) {
        self.agents.keep_pr_needs(needs);
    }

    fn agent_ids(&self) -> Option<Vec<String>> {
        let tree = self.agents.tree().ok()?;
        Some(tree.into_iter().map(|node| node.id.clone()).collect())
    }

    fn worktree_prs(&self) -> Vec<(String, u64)> {
        self.agents.worktree_prs()
    }

    fn door_of(&self, owner: &str) -> Option<String> {
        let tree = self.agents.tree().ok()?;
        tree.iter()
            .find(|node| node.id == owner)
            .and_then(|node| node.parent.clone())
            .filter(|parent| self.agents.is_door_now(parent))
    }

    fn open_prs(&self) -> Vec<u32> {
        self.todos.open_prs()
    }

    fn linked(&self, number: u32) -> Vec<u32> {
        self.todos.linked_open(number)
    }

    fn extension_holds(&self, number: u32) -> bool {
        self.todos.extension_holds_pr(number)
    }

    async fn hear(&self, hear: &Hear) {
        let Some(daemon) = self.me.get().and_then(std::sync::Weak::upgrade) else {
            return;
        };
        daemon.hear_pr(hear.todo, hear.report.clone()).await;
    }
}

struct Unread {
    paused: bool,
    refused: bool,
}

async fn round(watches: &PrWatches, project: &Path, host: &dyn Host) -> Unread {
    let _busy = rpc::busy::pass("pr_watch");
    register(watches, host);
    let linked: Linked = watches
        .all()
        .iter()
        .map(|row| (row.number, host.linked(row.number)))
        .collect();
    let reads = read(watches, project, host, &linked).await;
    let unread = Unread {
        paused: reads.iter().any(|(_, read)| *read == Err(Gap::Paused)),
        refused: reads
            .iter()
            .any(|(_, read)| matches!(read, Err(Gap::Waiting | Gap::Limited(_)))),
    };
    let (dues, hears) = watches.apply(&reads, &linked);
    for hear in &hears {
        host.hear(hear).await;
    }
    for due in dues {
        if host.extension_holds(due.number) {
            watches.noted(&due);
            continue;
        }
        if let (Some(owner), Some(body)) = (&due.owner, &due.body)
            && let Err(err) = host.note(owner, body).await
        {
            log::warn!("rupd: pr watch note to {owner} not sent: {}", err.message);
            continue;
        }
        if let Some((door, body)) = &due.escalate
            && let Err(err) = host.note(door, body).await
        {
            log::warn!(
                "rupd: pr watch escalation to {door} not sent: {}",
                err.message
            );
            continue;
        }
        watches.noted(&due);
    }
    unread
}

fn ending(data: &EventData) -> Option<&str> {
    match data {
        EventData::AgentStatus(event) if event.ended && event.status.kind != Kind::Done => {
            Some(&event.id)
        }
        _ => None,
    }
}

fn register(watches: &PrWatches, host: &dyn Host) -> bool {
    let before = watches.all().len();
    for (owner, number) in host.worktree_prs() {
        if let Ok(number) = u32::try_from(number) {
            watches.watching(number, &owner, host.door_of(&owner));
        }
    }
    for number in host.open_prs() {
        watches.watching_todo(number);
    }
    watches.all().len() != before
}

fn steered<'a>(data: &'a EventData, watches: &PrWatches) -> Option<&'a str> {
    match data {
        EventData::MessageSent(message) if message.from.kind == ActorKind::User => {
            Some(&message.to)
        }
        EventData::AgentStatus(event)
            if !event.ended && event.status.kind == Kind::Working && watches.capped(&event.id) =>
        {
            Some(&event.id)
        }
        _ => None,
    }
}

pub(crate) async fn watch(
    watches: Arc<PrWatches>,
    host: Arc<dyn Host>,
    project: PathBuf,
    every: Duration,
    mut events: rpc::Live,
) {
    host.keep(watches.needs());
    let mut next = Instant::now();
    let mut go = !watches.all().is_empty();
    let mut paused = false;
    let mut refused = false;
    let (wait, _) = host.github_wait();
    loop {
        if go && !paused {
            let unread = round(&watches, &project, host.as_ref()).await;
            (paused, refused) = (unread.paused, unread.refused);
            go = false;
            next = Instant::now() + every;
            host.keep(watches.needs());
        }
        let timed = !paused && watches.waiting();
        tokio::select! {
            event = events.recv() => {
                match event {
                    Ok(event) => {
                        if let Some(id) = ending(&event.data) {
                            watches.hand_off(|owner| owner == id);
                        } else if matches!(event.data, EventData::RailChanged)
                            && let Some(ids) = host.agent_ids()
                        {
                            watches.hand_off(|owner| !ids.iter().any(|id| id == owner));
                        } else if let EventData::AgentWorktreeState(state) = &event.data {
                            go = register(&watches, host.as_ref()) || watches.owns(&state.id);
                        } else if let Some(owner) = steered(&event.data, &watches) {
                            watches.reset(owner);
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    Err(_) => {}
                }
                host.keep(watches.needs());
            }
            () = agents::keychain::wait_while_paused(), if paused => {
                paused = false;
                go = true;
            }
            () = wait.ready(host.github_wait().1), if refused => {
                refused = false;
                go = true;
            }
            () = watches.changed.notified() => go = true,
            () = tokio::time::sleep_until(next), if timed => go = true,
        }
    }
}

#[cfg(test)]
#[path = "pr_watch_tests.rs"]
mod tests;
