//! CC1: an Agent whose context reaches the hand-off threshold is asked for its note at its next
//! Stop, stopped once it wrote it, and replaced by a fresh Agent that starts from the note.
use crate::call_it_a_day::{Day, NOTE_WAIT_MS};
use crate::*;
use contracts::{Event, EventData};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::io::{Read, Seek, SeekFrom};
use std::time::Duration;

const DEFAULT_TOKENS: u64 = 110_000;
const TUNE_TOKENS: std::ops::RangeInclusive<u64> = 100_000..=120_000;
const START_RETRY_MS: i64 = 5_000;
const START_WINDOW_MS: i64 = 60_000;
const HANDOFF_FAILED: &str = "Hand-off did not start a fresh agent; its note is kept to pick up";
const TAIL: u64 = 256 * 1024;

/// What the Daemon keeps about each Agent's context, and which Agents are mid hand-off.
#[derive(Default)]
pub(crate) struct ContextWatch {
    used: parking_lot::Mutex<HashMap<String, u64>>,
    handing: parking_lot::Mutex<HashSet<String>>,
}

impl ContextWatch {
    pub(crate) fn try_hand(&self, id: &str) -> bool {
        self.handing.lock().insert(id.to_owned())
    }

    pub(crate) fn release(&self, id: &str) {
        self.handing.lock().remove(id);
    }
}

#[derive(Clone)]
pub(crate) struct Reports {
    rail: Arc<dyn agents::RailRead>,
    pub(crate) sender: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    agents: Arc<agents::Agents>,
}

impl Reports {
    pub(crate) fn new(daemon: &Daemon) -> Self {
        Self {
            rail: Arc::clone(&daemon.rail),
            sender: Arc::clone(&daemon.sender),
            agents: Arc::clone(&daemon.agents),
        }
    }

    pub(crate) fn waiting(&self, id: &str) -> bool {
        let is_job = self
            .rail
            .tree()
            .ok()
            .and_then(|nodes| nodes.into_iter().find(|n| n.id == id))
            .is_some_and(|n| n.work().is_some());
        let Some(messages) = self.sender.get().filter(|_| is_job) else {
            return false;
        };
        let history = messages.history().unwrap_or_default();
        let Some(last) = history
            .iter()
            .rev()
            .find(|m| m.from.id == id && m.kind == contracts::message::MessageKind::Question)
        else {
            return false;
        };
        self.agents.live_door(&last.to)
            && !history.iter().any(|r| {
                r.reply_to == Some(last.id)
                    && r.status != contracts::message::MessageStatus::Pending
            })
    }

    pub(crate) fn attempt(&self, id: &str) -> Option<String> {
        self.rail
            .tree()
            .ok()
            .and_then(|nodes| nodes.into_iter().find(|n| n.id == id))
            .and_then(|n| n.attempt().map(|a| a.to_string()))
    }

    pub(crate) fn reported(&self, id: &str, attempt: Option<&str>) -> bool {
        let (Some(attempt), Some(messages)) = (attempt, self.sender.get()) else {
            return false;
        };
        messages
            .result_reports(id)
            .is_ok_and(|reports| reports.iter().any(|r| r.attempt == attempt))
    }
}

pub(crate) fn reported(
    rail: &Arc<dyn agents::RailRead>,
    sender: Option<&Arc<messages::Messages>>,
    id: &str,
) -> bool {
    let attempt = rail
        .tree()
        .ok()
        .and_then(|nodes| nodes.into_iter().find(|n| n.id == id))
        .and_then(|n| n.attempt().map(|a| a.to_string()));
    let (Some(attempt), Some(messages)) = (attempt, sender) else {
        return false;
    };
    messages
        .result_reports(id)
        .is_ok_and(|reports| reports.iter().any(|r| r.attempt == attempt))
}

enum Handed {
    Unchanged,
    Started,
    Failed,
}

/// The size at which an Agent is asked for its note: `RUPD_HANDOFF_TOKENS`, kept in 100k to 120k.
fn threshold(tuned: Option<u64>) -> u64 {
    tuned.map_or(DEFAULT_TOKENS, |n| {
        n.clamp(*TUNE_TOKENS.start(), *TUNE_TOKENS.end())
    })
}

/// The size after the latest assistant record at the end of a transcript.
fn transcript_usage(path: &str) -> Option<u64> {
    let mut file = std::fs::File::open(path).ok()?;
    let len = file.metadata().ok()?.len();
    file.seek(SeekFrom::Start(len.saturating_sub(TAIL))).ok()?;
    let mut text = String::new();
    file.take(TAIL).read_to_string(&mut text).ok()?;
    text.lines()
        .rev()
        .filter_map(|line| serde_json::from_str::<Value>(line).ok())
        .filter(|record| record.get("type").and_then(Value::as_str) == Some("assistant"))
        .find_map(|record| agents::claude_code::cut::usage_total(record.pointer("/message/usage")?))
}

impl Daemon {
    /// CC1: read the size an `agent.signal` carries; at a Stop over the threshold, hand off.
    pub(crate) fn watch_context(&self, params: &Value) {
        let (Some(id), Some(payload)) = (
            params.get("id").and_then(Value::as_str),
            params.get("payload"),
        ) else {
            return;
        };
        let stop = payload.get("hook_event_name").and_then(Value::as_str) == Some("Stop");
        let size = payload
            .get("usage")
            .and_then(agents::claude_code::cut::usage_total)
            .or_else(|| {
                let path = payload.get("transcript_path")?.as_str()?;
                stop.then(|| transcript_usage(path)).flatten()
            });
        if let Some(size) = size {
            self.context.used.lock().insert(id.to_owned(), size);
        }
        let over = self
            .context
            .used
            .lock()
            .get(id)
            .is_some_and(|size| *size >= threshold(self.observers.handoff_tokens));
        if !stop || !over || !self.agents.live_agent(id) {
            return;
        }
        let reports = Reports::new(self);
        if reports.reported(id, reports.attempt(id).as_deref()) || reports.waiting(id) {
            return;
        }
        if !self.context.handing.lock().insert(id.to_owned()) {
            return;
        }
        let Ok(day) = self.day() else {
            self.context.handing.lock().remove(id);
            return;
        };
        let (id, watch) = (id.to_owned(), Arc::clone(&self.context));
        tokio::spawn(async move {
            match day.hand_off(&id, &reports).await {
                Handed::Started => {
                    watch.used.lock().remove(&id);
                    watch.handing.lock().remove(&id);
                }
                Handed::Unchanged => {
                    watch.handing.lock().remove(&id);
                }
                Handed::Failed => {}
            }
        });
    }
}

impl Day {
    /// Asks `id` for its note, and once it is written stops `id` and starts its replacement.
    /// `Unchanged` when no note came within `NOTE_WAIT_MS`; `Failed` when no start succeeded within
    /// `START_WINDOW_MS` of the stop. A missing note is retried like a failed read (CC6), so a report
    /// landing meanwhile still stops the start (CC9); the last attempt starts without it (CN1).
    async fn hand_off(mut self, id: &str, reports: &Reports) -> Handed {
        self.ask(id).await;
        let due = self.agents.now() + NOTE_WAIT_MS;
        let pad = format!("note-{id}");
        loop {
            match tokio::time::timeout(Duration::from_millis(25), self.events.recv()).await {
                Ok(Ok(Event {
                    data: EventData::PadChanged(changed),
                    ..
                })) if changed.name == pad => break,
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => {
                    return Handed::Unchanged;
                }
                _ => {}
            }
            if self.agents.now() >= due {
                return Handed::Unchanged;
            }
        }
        let attempt = reports.attempt(id);
        if reports.reported(id, attempt.as_deref()) || reports.waiting(id) {
            return Handed::Unchanged;
        }
        let _continuing = self.agents.continuing(id);
        if self.call("agent.stop", json!({"id": id})).await.is_err() {
            return Handed::Unchanged;
        }
        let end = self.agents.now() + START_WINDOW_MS;
        loop {
            if reports.reported(id, attempt.as_deref()) {
                return Handed::Unchanged;
            }
            let retry = self.agents.now() + START_RETRY_MS;
            let last = retry > end;
            let started = self.start_fresh(id, &pad, reports.sender.get(), last).await;
            let err = match started {
                Ok(()) => return Handed::Started,
                Err(err) => err,
            };
            log::warn!("rupd: hand off of {id}: {}", err.message);
            if last {
                break;
            }
            while self.agents.now() < retry {
                let _ = tokio::time::timeout(Duration::from_millis(25), self.events.recv()).await;
            }
        }
        self.agents.show_error(id, HANDOFF_FAILED);
        Handed::Failed
    }

    async fn start_fresh(
        &self,
        id: &str,
        pad: &str,
        sender: Option<&Arc<messages::Messages>>,
        last: bool,
    ) -> Result<(), RpcError> {
        let read: Result<contracts::pad::Pad, RpcError> = self
            .reader
            .call("pad", "pad.read", json!({"name": pad}), Actor::user())
            .await;
        let note = match read {
            Ok(note) => note.text,
            Err(err) if last && err.code == rpc::code::NOT_FOUND => {
                agents::missing_note(&self.agents.pickable(id)?.name)
            }
            Err(err) => return Err(err),
        };
        let ctx = Ctx {
            actor: Actor::user(),
            bus: self.bus.clone(),
            touches: self.touches(),
        };
        let (text, carry) = crate::handoff::with_unread(sender, id, note);
        let moved = |node: &contracts::agent::RailNode, details: &str| carry.moved(node, details);
        self.agents
            .start_pickup(&ctx, id, pad, &text, false, Some(&moved))
            .await
            .map(drop)
    }
}
