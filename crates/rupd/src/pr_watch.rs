use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use contracts::agent::PrNeed;
use contracts::{Actor, EventData, Kind};
use parking_lot::Mutex;
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::sync::Notify;
use tokio::time::Instant;

use crate::digest::Reader;
use rpc::RpcError;

pub(crate) const EVERY: Duration = Duration::from_secs(60);
const MAX_NOTE: usize = 300;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub(crate) struct Watch {
    pub(crate) number: u32,
    pub(crate) owner: Option<String>,
    door: Option<String>,
    state: Option<PrNeed>,
    head: Option<String>,
}

pub(crate) struct PrWatches {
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
        let mut rows = self.rows.lock();
        if rows.iter().any(|row| row.number == number) {
            return;
        }
        rows.push(Watch {
            number,
            owner: Some(owner.to_owned()),
            door,
            state: None,
            head: None,
        });
        self.save(&rows);
        drop(rows);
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

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Listed {
    number: u32,
    #[serde(default)]
    head_ref_oid: String,
    #[serde(default)]
    merge_state_status: String,
    #[serde(default)]
    status_check_rollup: Vec<Check>,
}

#[derive(Deserialize)]
struct Check {
    name: Option<String>,
    context: Option<String>,
    conclusion: Option<String>,
    state: Option<String>,
}

impl Check {
    fn failed(&self) -> bool {
        let bad = |value: &Option<String>, set: &[&str]| {
            value.as_deref().is_some_and(|value| set.contains(&value))
        };
        bad(
            &self.conclusion,
            &["FAILURE", "TIMED_OUT", "STARTUP_FAILURE"],
        ) || bad(&self.state, &["FAILURE", "ERROR"])
    }
}

fn need_of(pr: &Listed) -> Option<(PrNeed, Option<String>)> {
    match pr.merge_state_status.as_str() {
        "DIRTY" => return Some((PrNeed::Conflicts, None)),
        "BEHIND" => return Some((PrNeed::Behind, None)),
        _ => {}
    }
    pr.status_check_rollup
        .iter()
        .find(|check| check.failed())
        .map(|check| {
            let name = check.name.clone().or_else(|| check.context.clone());
            (PrNeed::CheckFailed, name.or(Some(String::new())))
        })
}

fn note(number: u32, need: PrNeed, check: Option<&str>) -> String {
    let mut text = match need {
        PrNeed::Conflicts => format!("PR #{number} conflicts with main."),
        PrNeed::Behind => format!("PR #{number} is behind main."),
        PrNeed::CheckFailed => format!("PR #{number}: check failed"),
    };
    if let Some(name) = check.filter(|name| !name.is_empty()) {
        text.push_str(": ");
        text.push_str(name);
    }
    let mut end = text.len().min(MAX_NOTE);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    text.truncate(end);
    text
}

struct Due {
    number: u32,
    owner: Option<String>,
    need: PrNeed,
    head: String,
    body: String,
}

impl PrWatches {
    fn apply(&self, read: &[Listed]) -> Vec<Due> {
        let mut rows = self.rows.lock();
        rows.retain(|row| read.iter().any(|pr| pr.number == row.number));
        let mut due = Vec::new();
        for row in rows.iter_mut() {
            let Some(pr) = read.iter().find(|pr| pr.number == row.number) else {
                continue;
            };
            let Some((need, check)) = need_of(pr) else {
                row.state = None;
                continue;
            };
            if row.state == Some(need) && row.head.as_deref() == Some(pr.head_ref_oid.as_str()) {
                continue;
            }
            due.push(Due {
                number: row.number,
                owner: row.owner.clone(),
                need,
                head: pr.head_ref_oid.clone(),
                body: note(row.number, need, check.as_deref()),
            });
        }
        self.save(&rows);
        due
    }

    fn noted(&self, due: &Due) {
        let mut rows = self.rows.lock();
        if let Some(row) = rows.iter_mut().find(|row| row.number == due.number) {
            row.state = Some(due.need);
            row.head = Some(due.head.clone());
        }
        self.save(&rows);
    }
}

async fn read(project: &Path) -> Option<Vec<Listed>> {
    let text = crate::github::gh(
        project,
        &[
            "pr",
            "list",
            "--state",
            "open",
            "--limit",
            "500",
            "--json",
            "number,headRefOid,mergeStateStatus,statusCheckRollup",
        ],
        None,
    )
    .await
    .map_err(|err| log::debug!("rupd: pr watch read failed: {}", err.message))
    .ok()?;
    serde_json::from_str(&text)
        .map_err(|err| log::debug!("rupd: pr watch read unreadable: {err}"))
        .ok()
}

#[async_trait::async_trait]
pub(crate) trait Host: Send + Sync {
    async fn note(&self, to: &str, body: &str) -> Result<(), RpcError>;
    fn keep(&self, needs: BTreeMap<String, (PrNeed, u32)>);
    fn agent_ids(&self) -> Option<Vec<String>>;
}

pub(crate) struct Live {
    pub(crate) reader: Reader,
    pub(crate) agents: Arc<agents::Agents>,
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

    fn keep(&self, needs: BTreeMap<String, (PrNeed, u32)>) {
        self.agents.keep_pr_needs(needs);
    }

    fn agent_ids(&self) -> Option<Vec<String>> {
        let tree = self.agents.tree().ok()?;
        Some(tree.into_iter().map(|node| node.id.clone()).collect())
    }
}

async fn round(watches: &PrWatches, project: &Path, host: &dyn Host) {
    let _busy = rpc::busy::pass("pr_watch");
    let Some(listed) = read(project).await else {
        return;
    };
    for due in watches.apply(&listed) {
        if let Some(owner) = &due.owner
            && let Err(err) = host.note(owner, &due.body).await
        {
            log::warn!("rupd: pr watch note to {owner} not sent: {}", err.message);
            continue;
        }
        watches.noted(&due);
    }
}

fn ending(data: &EventData) -> Option<&str> {
    match data {
        EventData::AgentStatus(event) if event.ended && event.status.kind != Kind::Done => {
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
    let mut next = Instant::now();
    host.keep(watches.needs());
    loop {
        let idle = watches.all().is_empty();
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
                        }
                    }
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                    Err(_) => {}
                }
                host.keep(watches.needs());
            }
            () = watches.changed.notified() => {}
            () = tokio::time::sleep_until(next), if !idle => {
                round(&watches, &project, host.as_ref()).await;
                next = Instant::now() + every;
                host.keep(watches.needs());
            }
        }
    }
}

#[cfg(test)]
#[path = "pr_watch_tests.rs"]
mod tests;
