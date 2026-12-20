//! DCL6: once a Door's children have changed and then come to rest, the Door hears one settled
//! note, so it reconciles its Todos and Pads and summarizes. The note, the Door's reply and the
//! note's own delivery are never a child change, so none of them arms another.

use parking_lot::Mutex;
use std::collections::HashSet;
use std::path::Path;

use contracts::agent::{EndedBy, NodeKind};
use contracts::message::Message;
use contracts::{Actor, Kind};
use messages::digest::{DigestNode, DigestState};
use rusqlite::{Connection, OptionalExtension};
use serde_json::json;
use sha2::{Digest, Sha256};

use crate::digest::Reader;

/// Where the note names the child changes it answers, so a crash after sending finds it again.
const TOKEN: &str = "settlement:";

/// Where the stop note names the child changes it answers.
const STOP: &str = "settlement-stop:";

/// How long the children must have gone unchanged before the Door is told: a replayed Stop and
/// Working pair rests only for an instant, and costs the Door no turn.
const QUIET_MS: i64 = 2_000;

/// The markers `door_settlement` stores in `project.db`; in memory when none is given.
pub struct Settlements(Mutex<Connection>, i64);

impl Settlements {
    /// The store when `project.db` cannot be opened: markers last until the Daemon stops.
    pub fn in_memory() -> rusqlite::Result<Self> {
        let store = Self(Mutex::new(Connection::open_in_memory()?), QUIET_MS);
        store.migrate()?;
        Ok(store)
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        Ok(Self(Mutex::new(Connection::open(path)?), QUIET_MS))
    }

    /// The same store, telling a Door as soon as its children rest.
    #[cfg(test)]
    fn without_quiet(mut self) -> Self {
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

/// What the children are, as one string: it moves when a child finishes a turn, is replaced or
/// restarts, and by nothing the Door or the Daemon does.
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

/// Which settlement note a Door needs once its children rest.
enum DueKind {
    /// Open Jobs with no report of their current Attempt block settlement until the Door decides.
    Stop(Vec<String>),
    /// Every child is settled; `sent` is true when a crashed pass already sent the note.
    Settled {
        sent: bool,
        retry: bool,
        asks: Vec<String>,
        orders: Vec<String>,
    },
}

/// A Door whose children changed and now rest: the marker to answer and which note to send.
struct Due {
    door: String,
    marker: String,
    kind: DueKind,
}

/// Outcome of one settlement pass: earliest quiet wait remaining and the Doors waiting on it.
pub(crate) struct QuietWait {
    pub(crate) wait: std::time::Duration,
    pub(crate) doors: HashSet<String>,
}

/// Settle every Door in `state` (startup and lag recovery).
pub(crate) async fn settle_all(
    reader: &Reader,
    messages: &messages::Messages,
    store: &Settlements,
    state: &DigestState,
) -> Option<QuietWait> {
    let doors: Vec<String> = state.doors().iter().cloned().collect();
    settle_doors(reader, messages, store, state, &doors).await
}

fn stopped_by_door(agents: &agents::Agents, id: &str) -> Result<bool, rpc::RpcError> {
    Ok(agents
        .run_end(id)?
        .is_some_and(|end| end.ended_by == EndedBy::UserStop))
}

/// RC8901h: settle only `doors`, checking open Jobs and pending Messages only for a Door whose
/// children are finished and at rest.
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
    let mut quiet: Option<i64> = None;
    let mut quiet_doors = HashSet::new();
    let mut found = Vec::new();

    for door_id in doors {
        let Some(door) = state.node(door_id) else {
            continue;
        };
        if door.kind != NodeKind::Workstream {
            continue;
        }
        let stopped = door.status.as_ref().is_some_and(|s| s.kind == Kind::Done);
        if stopped
            || door.is_busy()
            || !state.door_has_finished_child(&door.id)
            || state.door_has_busy_child(&door.id)
        {
            continue;
        }
        let children = state.descendants(&door.id);
        let has_any_pending = std::iter::once(door.id.as_str())
            .chain(children.iter().map(|c| c.id.as_str()))
            .any(|id| state.pending_to(id).is_some());
        if has_any_pending {
            let ids: Vec<&str> = std::iter::once(door.id.as_str())
                .chain(children.iter().map(|c| c.id.as_str()))
                .collect();
            match messages.has_non_deferred_pending(&ids).await {
                Ok(true) => continue,
                Ok(false) => {}
                Err(err) => {
                    log::warn!(
                        "settlement could not read pending Messages for {}: {err}",
                        door.id
                    );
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
                continue;
            }
        }
        // The Door's own last turn counts too: a note answers a Door that has had the quiet
        // period to take what it was just given, such as a started Door's replayed backlog.
        let last = children
            .iter()
            .chain(std::iter::once(&door))
            .filter_map(|c| c.status.as_ref().map(|s| s.since))
            .max()
            .unwrap_or(0);
        let left = last + store.1 - now;
        if left > 0 {
            quiet = Some(quiet.map_or(left, |q| q.min(left)));
            quiet_doors.insert(door.id.clone());
            continue;
        }
        let marker = marker(&children);
        let mut jobs = Vec::new();
        let mut orders = Vec::new();
        let mut open_err = false;
        for child in &children {
            let attempt = child
                .attempt
                .as_ref()
                .map(ToString::to_string)
                .unwrap_or_default();
            match agents.is_open_job(&child.id, &attempt, |id| {
                Ok(messages
                    .result_reports(id)?
                    .into_iter()
                    .map(|report| report.attempt)
                    .collect())
            }) {
                Ok(true) => match stopped_by_door(agents, &child.id) {
                    Ok(false) => {
                        jobs.push(child.name.clone());
                        orders.extend(agents.order_text(&child.id));
                    }
                    Ok(true) => {}
                    Err(err) => {
                        log::warn!("settlement could not read how {} ended: {err}", child.id);
                        open_err = true;
                        break;
                    }
                },
                Ok(false) => {}
                Err(err) => {
                    log::warn!("settlement could not read open Jobs: {err}");
                    open_err = true;
                    break;
                }
            }
        }
        if open_err {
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
                continue;
            }
        };
        if settled.as_deref() == Some(&marker) {
            continue;
        }
        let order: Vec<&str> = state
            .nodes_in_order()
            .into_iter()
            .map(|node| node.id.as_str())
            .collect();
        let mut asked: Vec<&DigestNode> = children.clone();
        asked.sort_by_key(|child| order.iter().position(|id| *id == child.id));
        let asks = asked
            .iter()
            .flat_map(|child| &child.card_asks)
            .map(|ask| ask.ask.clone())
            .collect();
        found.push(Due {
            kind: DueKind::Settled {
                asks,
                orders,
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
                }
            }
            DueKind::Settled {
                sent,
                retry,
                asks,
                orders,
            } => {
                if !sent {
                    // Written before the note, so a crash after sending finds the note by its token.
                    let settled = match store.row(&door) {
                        Ok((settled, _)) => settled,
                        Err(err) => {
                            log::warn!("settlement of {door} not read: {err}");
                            continue;
                        }
                    };
                    if let Err(err) = store.write(&door, settled.as_deref(), Some(&marker)) {
                        log::warn!("settlement of {door} not stored: {err}");
                        continue;
                    }
                    let at = provenance::now_ms();
                    let mut settled = reader.settle_pads(&door, at, &orders);
                    if retry && settled.as_ref().is_none_or(|s| s.cleared.is_empty()) {
                        let since = store.pass_at(&door).unwrap_or(i64::MAX);
                        settled = reader.last_settle_pads(&door, since).or(settled);
                    }
                    let body = settled_body(&marker, &asks, settled.as_ref());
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
                        continue;
                    }
                }
                if let Err(err) = store.write(&door, Some(&marker), None) {
                    log::warn!("settlement of {door} not stored: {err}");
                }
            }
        }
    }
    quiet.map(|ms| QuietWait {
        wait: std::time::Duration::from_millis(ms.unsigned_abs() + 50),
        doors: quiet_doors,
    })
}

/// DCL6, DCL6b: the settled note; with Card asks it lays the summary out by them.
fn settled_body(marker: &str, asks: &[String], settled: Option<&pads::Settled>) -> String {
    let body = settled_summary(marker, asks);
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

fn settled_summary(marker: &str, asks: &[String]) -> String {
    let head = format!(
        "[settled] Every Agent in this Workstream is at rest ({TOKEN}{marker}). Read the \
         authoritative Todos and Pads, reconcile them with what the Agents reported, then \
         clear the finished children in one `workstream_clear_finished` call, and "
    );
    if asks.is_empty() {
        return format!(
            "{head}summarize for the user what is done and what remains, with the call's counts \
             and restore link."
        );
    }
    let list: String = asks
        .iter()
        .enumerate()
        .map(|(n, ask)| format!("\n{}. {ask}", n + 1))
        .collect();
    format!(
        "{head}summarize for the user what is done and what remains, with the call's counts \
         and restore link. Lay the summary out by the user's asks, which the Agents' cards list \
         as still open or newly proven, in this order:{list}\nWrite one chapter per ask, titled \
         with the ask. Under each chapter write 2 to 5 outcomes, each titled by what exists now \
         (a merged PR, a Pad, a passing check) with its link. Merge chapters that repeat work on \
         one thing into one, and leave chores out. The summary stays on this machine: publish \
         nothing, send nothing off it, call no Deliverable or GitHub write, and ask for no \
         approval."
    )
}

#[cfg(test)]
#[path = "settlement_tests.rs"]
mod tests;
