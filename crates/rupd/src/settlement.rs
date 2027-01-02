use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::Path;

use contracts::agent::{EndedBy, NodeKind};
use contracts::message::Message;
use contracts::{Actor, Kind};
use messages::digest::{DigestNode, DigestState};
use rusqlite::{Connection, OptionalExtension};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::digest::Reader;

const TOKEN: &str = "settlement:";

const STOP: &str = "settlement-stop:";

const QUIET_MS: i64 = 2_000;

const RETRY_MS: i64 = 5_000;

pub struct Settlements(Mutex<Connection>, i64);

impl Settlements {
    pub fn in_memory() -> rusqlite::Result<Self> {
        let store = Self(Mutex::new(Connection::open_in_memory()?), QUIET_MS);
        store.migrate()?;
        Ok(store)
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Ok(Self(Mutex::new(Connection::open(path)?), QUIET_MS))
    }

    #[cfg(test)]
    pub(crate) fn without_quiet(mut self) -> Self {
        self.1 = 0;
        self
    }

    fn migrate(&self) -> rusqlite::Result<()> {
        let db = self.0.lock();
        db.execute_batch(include_str!(
            "../../storage/migrations/project/0050-door-settlement.sql"
        ))?;
        db.execute_batch(include_str!(
            "../../storage/migrations/project/0098-door-settlement-pass.sql"
        ))
    }

    fn pass_at(&self, door: &str) -> Option<i64> {
        let db = self.0.lock();
        db.query_row(
            "SELECT pass_at FROM door_settlement WHERE door = ?1",
            [door],
            |row| row.get(0),
        )
        .ok()
        .flatten()
    }

    fn row(&self, door: &str) -> rusqlite::Result<(Option<String>, Option<String>)> {
        let db = self.0.lock();
        Ok(db
            .query_row(
                "SELECT settled, publishing FROM door_settlement WHERE door = ?1",
                [door],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .optional()?
            .unwrap_or_default())
    }

    fn write(
        &self,
        door: &str,
        settled: Option<&str>,
        publishing: Option<&str>,
    ) -> rusqlite::Result<()> {
        let db = self.0.lock();
        db.execute(
            "INSERT INTO door_settlement (door, settled, publishing, pass_at) VALUES (?1, ?2, ?3, ?4)
             ON CONFLICT(door) DO UPDATE SET settled = ?2,
               pass_at = CASE WHEN publishing IS ?3 THEN pass_at ELSE ?4 END,
               publishing = ?3",
            rusqlite::params![door, settled, publishing, provenance::now_ms()],
        )
        .map(drop)
    }
}

fn marker(children: &[&DigestNode]) -> String {
    let mut parts: Vec<String> = children
        .iter()
        .map(|c| {
            let finished = c.status.as_ref().map_or("0", |s| s.finished.as_str());
            format!(
                "{}/{}/{finished}",
                c.id,
                c.attempt
                    .as_ref()
                    .map_or("", contracts::agent::Ordinal::as_str)
            )
        })
        .collect();
    parts.sort();
    let sum = Sha256::digest(parts.join("\n"));
    sum.iter().take(8).map(|b| format!("{b:02x}")).collect()
}

enum DueKind {
    Stop(Vec<String>),
    Settled {
        sent: bool,
        retry: bool,
        needed: Vec<String>,
    },
}

struct Due {
    door: String,
    marker: String,
    kind: DueKind,
}

pub(crate) struct QuietWait {
    pub(crate) wait: std::time::Duration,
    pub(crate) doors: HashSet<String>,
}

#[derive(Default)]
struct Later {
    ms: Option<i64>,
    doors: HashSet<String>,
}

impl Later {
    fn add(&mut self, door: &str, ms: i64) {
        self.ms = Some(self.ms.map_or(ms, |have| have.min(ms)));
        self.doors.insert(door.to_owned());
    }
}

pub(crate) async fn settle_all(
    reader: &Reader,
    messages: &messages::Messages,
    store: &Settlements,
    state: &DigestState,
) -> Option<QuietWait> {
    let doors: Vec<String> = state.doors().iter().cloned().collect();
    settle_doors(reader, messages, store, state, &doors).await
}

async fn stopped_by_door(agents: &agents::Agents, id: &str) -> Result<bool, rpc::RpcError> {
    Ok(agents
        .run_end(id)
        .await?
        .is_some_and(|end| end.ended_by == EndedBy::UserStop))
}

pub(crate) async fn settle_doors(
    reader: &Reader,
    messages: &messages::Messages,
    store: &Settlements,
    state: &DigestState,
    doors: &[String],
) -> Option<QuietWait> {
    if doors.is_empty() {
        return None;
    }
    let agents = reader.agents()?;
    let now = provenance::now_ms();
    let mut later = Later::default();
    let mut found = Vec::new();

    for door_id in doors {
        let Some(door) = state.node(door_id) else {
            continue;
        };
        if door.kind != NodeKind::Workstream {
            continue;
        }
        let stopped =
            door.has_ended() && door.status.as_ref().is_some_and(|s| s.kind == Kind::Done);
        if stopped
            || door.is_busy()
            || !state.door_has_finished_child(&door.id)
            || state.door_has_busy_child(&door.id)
        {
            continue;
        }
        let children = state.descendants(&door.id);
        let receivers: Vec<&str> = std::iter::once(door.id.as_str())
            .chain(
                children
                    .iter()
                    .filter(|c| !c.has_ended() && !state.undelivered().contains_key(&c.id))
                    .map(|c| c.id.as_str()),
            )
            .collect();
        if receivers.iter().any(|id| state.pending_to(id).is_some()) {
            match messages.has_non_deferred_pending(&receivers).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(err) => {
                    log::warn!(
                        "settlement could not read pending Messages for {}: {err}",
                        door.id
                    );
                    later.add(&door.id, RETRY_MS);
                    continue;
                }
            }
        }
        match messages.waiting_count_unquiet(&door.id).await {
            Ok(0) => {}
            Ok(_) => continue,
            Err(err) => {
                log::warn!(
                    "settlement could not read waiting count for {}: {err}",
                    door.id
                );
                later.add(&door.id, RETRY_MS);
                continue;
            }
        }
        let last = children
            .iter()
            .chain(std::iter::once(&door))
            .filter_map(|c| c.status.as_ref().map(|s| s.since))
            .max()
            .unwrap_or(0);
        let left = last + store.1 - now;
        if left > 0 {
            later.add(&door.id, left);
            continue;
        }
        let marker = marker(&children);
        let mut jobs = Vec::new();
        let mut needed: Vec<String> = children
            .iter()
            .map(|child| format!("note-{}", child.id))
            .collect();
        let mut open_err = false;
        for child in &children {
            let attempt = child
                .attempt
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            let open = agents
                .is_open_job(&child.id, &attempt, |id| {
                    Ok(messages
                        .result_reports(id)?
                        .into_iter()
                        .map(|report| report.attempt)
                        .collect())
                })
                .await;
            match open {
                Ok(true) => {
                    needed.extend(agents.order_text(&child.id).await);
                    match stopped_by_door(agents, &child.id).await {
                        Ok(false) => jobs.push(child.name.clone()),
                        Ok(true) => {}
                        Err(err) => {
                            log::warn!("settlement could not read how {} ended: {err}", child.id);
                            open_err = true;
                            break;
                        }
                    }
                }
                Ok(false) => {}
                Err(err) => {
                    log::warn!("settlement could not read open Jobs: {err}");
                    open_err = true;
                    break;
                }
            }
        }
        if open_err {
            later.add(&door.id, RETRY_MS);
            continue;
        }
        if !jobs.is_empty() {
            let (waiting_on_door, told) = state.stop_note_state(&door.id, &marker);
            if waiting_on_door {
                continue;
            }
            if !told {
                found.push(Due {
                    door: door.id.clone(),
                    marker,
                    kind: DueKind::Stop(jobs),
                });
                continue;
            }
        }
        let (settled, publishing) = match store.row(&door.id) {
            Ok(row) => row,
            Err(err) => {
                log::warn!("settlement of {} not read: {err}", door.id);
                later.add(&door.id, RETRY_MS);
                continue;
            }
        };
        if settled.as_deref() == Some(&marker) {
            continue;
        }
        found.push(Due {
            kind: DueKind::Settled {
                needed,
                sent: publishing.as_deref() == Some(&marker)
                    && state.has_settled_note(&door.id, &marker),
                retry: publishing.as_deref() == Some(&marker),
            },
            door: door.id.clone(),
            marker,
        });
    }

    for due in found {
        let Due { door, marker, kind } = due;
        match kind {
            DueKind::Stop(stop) => {
                let body = format!(
                    "[stopped] Every Agent in this Workstream is at rest, but {} has no report of its \
                     current Attempt ({STOP}{marker}). For each, resume it with \
                     `agent_resume`, replace it with `agent_spawn`, or end it with `agent_stop`; the \
                     Workstream settles after you have.",
                    stop.join(", ")
                );
                let reply = reader
                    .call::<Message>(
                        "message",
                        "message.send",
                        json!({"to": door, "kind": "note", "body": body}),
                        Actor::daemon(),
                    )
                    .await;
                if let Err(err) = reply {
                    log::warn!("stop note for {door} not sent: {err}");
                    later.add(&door, RETRY_MS);
                }
            }
            DueKind::Settled {
                sent,
                retry,
                needed,
            } => {
                if !sent {
                    match reader.load_state().await {
                        Ok(fresh) if !fresh.door_has_busy_child(&door) => {}
                        Ok(_) => continue,
                        Err(err) => {
                            log::warn!("settlement of {door} not re-read: {err}");
                            later.add(&door, RETRY_MS);
                            continue;
                        }
                    }
                    let settled = match store.row(&door) {
                        Ok((settled, _)) => settled,
                        Err(err) => {
                            log::warn!("settlement of {door} not read: {err}");
                            later.add(&door, RETRY_MS);
                            continue;
                        }
                    };
                    if let Err(err) = store.write(&door, settled.as_deref(), Some(&marker)) {
                        log::warn!("settlement of {door} not stored: {err}");
                        later.add(&door, RETRY_MS);
                        continue;
                    }
                    let at = provenance::now_ms();
                    let holds_work = match reader
                        .call::<Vec<contracts::todo::TodoRow>>(
                            "todo",
                            "todo.list",
                            Value::Null,
                            Actor::daemon(),
                        )
                        .await
                    {
                        Ok(todos) => todos
                            .iter()
                            .any(|t| !t.done && t.home.as_deref() == Some(door.as_str())),
                        Err(err) => {
                            log::warn!("Todos of {door} not read: {err}");
                            true
                        }
                    };
                    let mut settled = if holds_work {
                        None
                    } else {
                        reader.settle_pads(&door, at, &needed)
                    };
                    if retry && settled.as_ref().is_none_or(|s| s.cleared.is_empty()) {
                        let since = store.pass_at(&door).unwrap_or(i64::MAX);
                        settled = reader.last_settle_pads(&door, since).or(settled);
                    }
                    let body = settled_body(&marker, settled.as_ref());
                    let reply = reader
                        .call::<Message>(
                            "message",
                            "message.send",
                            json!({"to": door, "kind": "note", "body": body}),
                            Actor::daemon(),
                        )
                        .await;
                    if let Err(err) = reply {
                        log::warn!("settled note for {door} not sent: {err}");
                        later.add(&door, RETRY_MS);
                        continue;
                    }
                }
                if let Err(err) = store.write(&door, Some(&marker), None) {
                    log::warn!("settlement of {door} not stored: {err}");
                    later.add(&door, RETRY_MS);
                }
            }
        }
    }
    later.ms.map(|ms| QuietWait {
        wait: std::time::Duration::from_millis(ms.unsigned_abs() + 50),
        doors: later.doors,
    })
}

fn settled_body(marker: &str, settled: Option<&pads::Settled>) -> String {
    let body = settled_summary(marker);
    let Some(settled) = settled.filter(|settled| !settled.cleared.is_empty()) else {
        return body;
    };
    let cleared = &settled.cleared;
    format!(
        "{body}\nCleared {} Pads in project {}: {}. Keep what the next round needs with pad_keep, or bring one \
         back with pad_restore.",
        cleared.len(),
        settled.project,
        cleared
            .iter()
            .map(|pad| format!("{} ({})", pad.name, pad.operation))
            .collect::<Vec<_>>()
            .join(", ")
    )
}

fn settled_summary(marker: &str) -> String {
    format!(
        "[settled] Every Agent in this Workstream is at rest ({TOKEN}{marker}). Read the \
         authoritative Todos and Pads, reconcile them with what the Agents reported, then \
         clear the finished children in one `workstream_clear_finished` call, and summarize \
         for the user what is done and what remains, with the call's counts and restore link."
    )
}

#[cfg(test)]
#[path = "settlement_tests.rs"]
mod tests;
