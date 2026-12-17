//! B41 to B44, B56a to B56c: the Daemon decides from `agent.status` Events when an Agent's Wake
//! request holds, fires it as one Message, sets at most one timer for the earliest open request's
//! deadline, and sends a parent the note of a child that fails or needs the user (B43). Requests
//! live in `project.db`, so a restart decides them again from the Event log and due times.

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use contracts::agent::{DigestEntry, NodeKind, RailNode, WakeParams, Woken};
use contracts::{Actor, ActorKind, Event, EventData, Kind};
use rpc::{Bus, RpcError, code};
use tokio::sync::broadcast::error::RecvError;

use crate::digest::Reader;

/// `WakeParams` whose `ids` and `within` were checked while parsing.
#[derive(serde::Deserialize)]
#[serde(try_from = "WakeParams")]
struct WakeRequest(WakeParams);

impl TryFrom<WakeParams> for WakeRequest {
    type Error = &'static str;

    fn try_from(params: WakeParams) -> Result<Self, Self::Error> {
        if params.ids.is_empty() || params.ids.len() > 20 {
            return Err("ids must name 1 to 20 Agents");
        }
        if let Some(within) = params.within
            && !(messages::wake::MIN_WITHIN_MIN..=messages::wake::MAX_WITHIN_MIN).contains(&within)
        {
            return Err("within must be 1 to 1440 minutes");
        }
        Ok(Self(params))
    }
}

pub(super) fn parse_request(params: serde_json::Value) -> Result<WakeParams, RpcError> {
    Ok(rpc::params::<WakeRequest>(params)?.0)
}

/// What the deciding task remembers between Events: serialised by its lock, so a registration and a
/// live Event never decide one request at once.
#[derive(Default)]
pub struct Gate {
    /// The Kind each Agent had at its last Event, to see a change into `error` or `needs-you`.
    kinds: HashMap<String, Kind>,
    /// B56b: the earliest due time the single timer is currently armed for, `None` when no timer exists.
    armed_due: Option<i64>,
}

/// A request that fired: its waiter and the Agents it named.
struct Fired {
    waiter: String,
    ids: Vec<String>,
}

enum WakeStep {
    Due,
    Notified,
    Event(Result<Event, RecvError>),
}

#[derive(Clone)]
pub struct Waker {
    pub agents: Arc<agents::Agents>,
    pub reader: Reader,
    pub messages: Arc<messages::Messages>,
    pub digests: Arc<messages::digest::Seen>,
    pub bus: Bus,
    pub gate: Arc<tokio::sync::Mutex<Gate>>,
    pub notify: Arc<tokio::sync::Notify>,
    pub clock_file: Option<PathBuf>,
    pub todos: Arc<todos::Todos>,
    pub ctx: Arc<rpc::Ctx>,
}

pub(crate) fn is_agent(node: &RailNode) -> bool {
    match node.kind() {
        NodeKind::Group | NodeKind::Extension => false,
        NodeKind::Agent => true,
        NodeKind::Workstream => node.attempt().is_some(),
    }
}

fn kind_of(nodes: &[RailNode], id: &str) -> Option<Kind> {
    nodes
        .iter()
        .find(|node| node.id == id && is_agent(node))
        .and_then(|node| node.status().map(|status| status.kind))
}

/// TS16: finished by Kind, except an `idle` that is only the start-up prompt of a first prompt
/// still owed. B48a, B9990: a `needs-you` Agent still holding the waiter's Message is not finished.
fn finished_of(
    nodes: &[RailNode],
    id: &str,
    owing: &HashSet<String>,
    pending_to: &HashSet<String>,
) -> bool {
    match kind_of(nodes, id) {
        Some(Kind::Idle) => !owing.contains(id),
        Some(Kind::NeedsYou) => !pending_to.contains(id),
        Some(kind) => messages::wake::finished(kind),
        None => false,
    }
}

fn label_of(nodes: &[RailNode], id: &str) -> Option<String> {
    nodes
        .iter()
        .find(|node| node.id == id && is_agent(node))
        .and_then(|node| node.status().map(|status| status.label.clone()))
}

/// B56b: whole minutes `id` has stayed in its current Kind at `now` (`0` below a minute).
fn minutes_in_kind(nodes: &[RailNode], id: &str, now: i64) -> u64 {
    let Some(since) = nodes
        .iter()
        .find(|node| node.id == id && is_agent(node))
        .and_then(|node| node.status().map(|status| status.since))
    else {
        return 0;
    };
    u64::try_from(now.saturating_sub(since).max(0) / 60_000).unwrap_or(0)
}

/// B48(a), DCL3e: "already working", then the first label that names what a hold waits on.
fn why_working(labels: Vec<String>) -> String {
    match labels.iter().find(|label| label.starts_with("waiting on ")) {
        Some(label) => format!("already working, {label}"),
        None => "already working".to_owned(),
    }
}

impl Waker {
    /// B41: `agent.wake`. Saves the request, decides it at once, and answers `{id, fired}`.
    pub async fn ask(&self, caller: &Actor, params: WakeParams) -> Result<Woken, RpcError> {
        if caller.kind != ActorKind::Agent {
            return Err(RpcError::forbidden("only an Agent may ask to be woken"));
        }
        let WakeParams { ids, any, within } = WakeRequest::try_from(params)
            .map_err(|message| RpcError::new(code::INVALID_PARAMS, message))?
            .0;
        let mut seen = std::collections::HashSet::new();
        if let Some(repeated) = ids.iter().find(|id| !seen.insert(id.as_str())) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("{} is named twice", self.agents.rail_name(repeated)?),
            ));
        }
        if ids.contains(&caller.id) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "an Agent cannot wait on itself",
            ));
        }
        let mut gate = self.gate.lock().await;
        // The head is read before the Rail, so a finish between the two is replayed below.
        let head = self.bus.subscribe_after(Default::default())?.head();
        let nodes = self.reader.rail().await?;
        if ids.iter().any(|id| kind_of(&nodes, id).is_none()) {
            return Err(RpcError::not_found("an Agent that is gone"));
        }
        let owing = self.agents.owing_first_turn()?;
        let pending_to = self.messages.receivers_holding(&caller.id)?;
        let present: Vec<String> = ids
            .iter()
            .filter(|id| finished_of(&nodes, id, &owing, &pending_to))
            .cloned()
            .collect();
        let wake = self.messages.save_wake(
            &caller.id,
            &ids,
            any.unwrap_or(false),
            &present,
            head,
            within,
        )?;
        let id = wake.id;
        let replay = self.replay(&wake);
        self.decide(&mut gate, wake, &replay, &nodes).await;
        let fired = self.messages.wake(id)?.is_none();
        drop(gate);
        if !fired {
            self.notify.notify_one();
        }
        // B48(a): the one reason a request is saved and waits.
        let why = (!fired)
            .then(|| why_working(ids.iter().filter_map(|id| label_of(&nodes, id)).collect()));
        Ok(Woken { id, fired, why })
    }

    /// B44: the saved Events a request has not yet been decided on; none when the log no longer
    /// keeps them, so the present Kinds decide.
    fn replay(&self, wake: &messages::wake::Wake) -> Vec<Event> {
        match self.bus.saved_after(wake.seen) {
            Ok((events, _)) => events,
            Err(err) if err.code == code::EVENTS_EXPIRED => Vec::new(),
            Err(err) => {
                log::warn!("rupd: wake: the event log was not read: {}", err);
                Vec::new()
            }
        }
    }

    /// Decides `wake` from `events`, in order, and the Kinds in `nodes`: records what finished, and
    /// fires the request when it holds. Returns what fired.
    async fn decide(
        &self,
        _gate: &mut Gate,
        mut wake: messages::wake::Wake,
        events: &[Event],
        nodes: &[RailNode],
    ) -> Option<Fired> {
        let before = (wake.finished.clone(), wake.seen);
        let owing = self.agents.owing_first_turn().unwrap_or_default();
        let pending_to = self
            .messages
            .receivers_holding(&wake.waiter)
            .unwrap_or_default();
        for event in events {
            if let Some(seq) = event.seq {
                wake.seen = wake.seen.max(seq);
            }
            if let EventData::AgentStatus(status) = &event.data
                && wake.ids.contains(&status.id)
                && messages::wake::finished(status.status.kind)
                && !(status.status.kind == Kind::Idle && owing.contains(&status.id))
                && !(status.status.kind == Kind::NeedsYou && pending_to.contains(&status.id))
                && !wake.finished.contains(&status.id)
            {
                { use std::io::Write; let _ = writeln!(std::fs::OpenOptions::new().create(true).append(true).open("/tmp/wakediag.txt").unwrap(), "EVENT {:?} {:?} owing={:?} seq={:?} wakeseen={}", std::time::SystemTime::now(), status.status, owing, event.seq, wake.seen); }
                wake.finished.push(status.id.clone());
            }
        }
        for id in wake.ids.clone() {
            // B41(c): an Agent that is gone counts as finished, with Kind `done`.
            let finished =
                kind_of(nodes, &id).is_none() || finished_of(nodes, &id, &owing, &pending_to);
            if finished && !wake.finished.contains(&id) {
                { use std::io::Write; let _ = writeln!(std::fs::OpenOptions::new().create(true).append(true).open("/tmp/wakediag.txt").unwrap(), "NODE {:?} owing={:?} rows={} ids={:?} t={:?}", kind_of(nodes,&id), owing, self.agents.diag_rows(), wake.ids, std::time::SystemTime::now()); }
                wake.finished.push(id);
            }
        }
        if !wake.holds() {
            if (wake.finished.clone(), wake.seen) != before
                && let Err(err) = self.messages.keep_wake(wake.id, &wake.finished, wake.seen)
            {
                log::warn!("rupd: wake: not kept: {}", err);
            }
            return None;
        }
        if kind_of(nodes, &wake.waiter) == Some(Kind::Done) {
            if (wake.finished.clone(), wake.seen) != before {
                let _ = self.messages.keep_wake(wake.id, &wake.finished, wake.seen);
            }
            return None;
        }
        let state = match self.reader.load_state().await {
            Ok(state) => state,
            Err(err) => {
                log::warn!("rupd: wake: not fired: {err}");
                return None;
            }
        };
        let entries: Result<Vec<DigestEntry>, _> =
            wake.ids.iter().map(|id| self.entry(id, &state)).collect();
        let entries = match entries {
            Ok(entries) => entries,
            Err(err) => {
                log::warn!("rupd: wake: not fired: {err}");
                return None;
            }
        };
        // DTC3: the change that finished these Agents is a digest the waiter gets in the Message
        // this request fires, not in a second turn after it, so it is stored before the request is.
        self.messages
            .push_changes_state(&self.digests, &state)
            .await;
        let body = messages::wake::note_body(&entries);
        match self
            .messages
            .fire_wake(wake.id, &wake.waiter, wake.ids.clone(), body)
            .await
        {
            Ok(true) => Some(Fired {
                waiter: wake.waiter,
                ids: wake.ids,
            }),
            Ok(false) => None,
            Err(err) => {
                log::warn!("rupd: wake: not fired: {}", err);
                None
            }
        }
    }

    fn entry(
        &self,
        id: &str,
        state: &messages::digest::DigestState,
    ) -> Result<DigestEntry, RpcError> {
        if let Some(entry) = self.digests.entry_of_state(id, state, false) {
            return Ok(entry);
        }
        Ok(DigestEntry {
            name: self.agents.rail_name(id)?,
            kind: Kind::Done,
            last: String::new(),
            todos: 0,
            link: None,
            pads: Vec::new(),
        })
    }

    /// B56b: fires `wake` as a deadline note in the one atomic write of B42.
    /// Returns `true` when the request left the open table; `false` when it stayed open and
    /// should be deferred until a later event.
    async fn fire_deadline(
        &self,
        _gate: &mut Gate,
        wake: messages::wake::Wake,
        nodes: &[RailNode],
        now: i64,
    ) -> bool {
        if !nodes.iter().any(|node| node.id == wake.waiter) {
            if let Err(err) = self.messages.drop_wakes_of(&wake.waiter) {
                log::warn!("rupd: wake: not dropped: {err}");
                return false;
            }
            return true;
        }
        if kind_of(nodes, &wake.waiter) == Some(Kind::Done) {
            return false;
        }
        let state = match self.reader.load_state().await {
            Ok(state) => state,
            Err(err) => {
                log::warn!("rupd: wake: deadline not fired: {err}");
                return false;
            }
        };
        let entries: Result<Vec<(DigestEntry, u64)>, RpcError> = wake
            .ids
            .iter()
            .map(|id| Ok((self.entry(id, &state)?, minutes_in_kind(nodes, id, now))))
            .collect();
        let entries = match entries {
            Ok(entries) => entries,
            Err(err) => {
                log::warn!("rupd: wake: deadline not fired: {err}");
                return false;
            }
        };
        let body = messages::wake::deadline_body(&entries);
        match self
            .messages
            .fire_wake(wake.id, &wake.waiter, wake.ids, body)
            .await
        {
            Ok(_) => true,
            Err(err) => {
                log::warn!("rupd: wake: deadline not fired: {err}");
                false
            }
        }
    }

    /// B56b(b), (d), B56c(d): an overdue `wake` is decided first from the Events it was not yet
    /// decided on and the present Kinds, so a finish the Daemon already holds fires it as B42; only
    /// a request still open after that fires its deadline note. A removed waiter's request goes
    /// to `fire_deadline` as it is, which drops it (B41(f)). Returns `false` when it stayed open
    /// and should be deferred until a later event.
    async fn fire_overdue(
        &self,
        gate: &mut Gate,
        wake: messages::wake::Wake,
        nodes: &[RailNode],
        now: i64,
    ) -> bool {
        if !nodes.iter().any(|node| node.id == wake.waiter) {
            return self.fire_deadline(gate, wake, nodes, now).await;
        }
        let id = wake.id;
        let replay = self.replay(&wake);
        if self.decide(gate, wake, &replay, nodes).await.is_some() {
            return true;
        }
        match self.messages.wake(id) {
            Ok(Some(still_open)) => self.fire_deadline(gate, still_open, nodes, now).await,
            _ => true,
        }
    }

    async fn fire_due(&self, deferred: &mut HashSet<u32>) {
        let mut gate = self.gate.lock().await;
        let Ok(nodes) = self.reader.rail().await else {
            return;
        };
        let now = self.messages.now_ms();
        self.fire_kills(&nodes, now).await;
        let wakes = self.messages.wakes().unwrap_or_default();
        for wake in wakes {
            let id = wake.id;
            if deferred.contains(&id) || wake.due_at.is_none_or(|due| due > now) {
                continue;
            }
            if !self.fire_overdue(&mut gate, wake, &nodes, now).await {
                deferred.insert(id);
            }
        }
    }

    fn earliest_due(&self, deferred: &HashSet<u32>) -> Option<i64> {
        let wake = self.messages.wakes().ok().and_then(|wakes| {
            wakes
                .into_iter()
                .filter(|wake| !deferred.contains(&wake.id))
                .filter_map(|wake| wake.due_at)
                .min()
        });
        [wake, self.earliest_kill()].into_iter().flatten().min()
    }

    /// T9432c: the start of the earliest unfired `kill_on` of an open Todo, on the Daemon's clock.
    fn earliest_kill(&self) -> Option<i64> {
        self.todos
            .unfired_kills()
            .ok()?
            .iter()
            .filter_map(|kill| crate::kill::starts_at(&kill.kill_on))
            .min()
    }

    /// T9432b: each unfired kill date that has begun fires once: a note to an owner that is an
    /// Agent on the Rail, else an unread comment by the Daemon that Needs you lists.
    async fn fire_kills(&self, nodes: &[RailNode], now: i64) {
        let Ok(kills) = self.todos.unfired_kills() else {
            return;
        };
        for kill in kills {
            if crate::kill::starts_at(&kill.kill_on).is_none_or(|start| start > now) {
                continue;
            }
            let agent = kill
                .owner
                .as_ref()
                .filter(|owner| owner.kind == ActorKind::Agent)
                .filter(|owner| {
                    nodes
                        .iter()
                        .any(|node| node.id == owner.id && is_agent(node))
                });
            let fired = match agent {
                None => self.todos.fire_kill_for_user(&self.ctx, &kill),
                Some(owner) => match self.todos.mark_kill_fired(kill.id, &kill.kill_on) {
                    Ok(true) => self
                        .reader
                        .call::<contracts::message::Message>(
                            "message",
                            "message.send",
                            serde_json::json!({"to": owner.id, "kind": "note", "body": kill.body()}),
                            Actor::daemon(),
                        )
                        .await
                        .map(|_| true),
                    other => other,
                },
            };
            if let Err(err) = fired {
                log::warn!("rupd: kill date of todo {} not fired: {}", kill.id, err);
            }
        }
    }

    async fn set_armed(&self, due: Option<i64>) {
        self.gate.lock().await.armed_due = due;
    }

    #[cfg(test)]
    async fn armed_due(&self) -> Option<i64> {
        self.gate.lock().await.armed_due
    }

    /// B44, B56c: decides every open request again, from the log and present Kinds first (B56c(d)),
    /// then fires any remaining overdue request as a deadline note once without a wait (B56c(b)).
    async fn recover(&self, deferred: &mut HashSet<u32>) {
        let wakes = match self.messages.wakes() {
            Ok(wakes) => wakes,
            Err(err) => {
                log::warn!("rupd: wake: requests not read: {}", err);
                return;
            }
        };
        if wakes.is_empty() {
            return;
        }
        let Ok(nodes) = self.reader.rail().await else {
            return;
        };
        let mut gate = self.gate.lock().await;
        let now = self.messages.now_ms();
        for wake in wakes {
            let id = wake.id;
            let due_at = wake.due_at;
            if due_at.is_some_and(|due| due <= now) {
                if !self.fire_overdue(&mut gate, wake, &nodes, now).await {
                    deferred.insert(id);
                }
                continue;
            }
            let replay = self.replay(&wake);
            if self
                .decide(&mut gate, wake, &replay, &nodes)
                .await
                .is_none()
                && due_at.is_none()
                && let Err(err) = self.messages.assign_missing_due(id)
            {
                log::warn!("rupd: wake: due time not set: {err}");
            }
        }
    }

    /// One live Event: decide each request it can move, end the requests of an Agent that ended
    /// (B41(f)), and send a parent the note of a child in `error` or `needs-you` (B43).
    async fn live(&self, event: Event) {
        let status = match &event.data {
            EventData::AgentStatus(status) => Some(status),
            EventData::RailChanged
            | EventData::RailNodesChanged(_)
            | EventData::MessageDelivered(_)
            | EventData::MessageDropped(_) => None,
            _ => return,
        };
        let mut gate = self.gate.lock().await;
        let wakes = self.messages.wakes().unwrap_or_default();
        let attention_due = status.is_some_and(|status| {
            let previous = gate.kinds.insert(status.id.clone(), status.status.kind);
            previous != Some(status.status.kind)
                && matches!(status.status.kind, Kind::Error | Kind::NeedsYou)
        });
        if wakes.is_empty() && !attention_due {
            return;
        }
        let Ok(nodes) = self.reader.rail().await else {
            return;
        };
        let mut fired = Vec::new();
        for wake in wakes {
            // B41(f): a removed waiter ends its requests. One that stopped keeps them, unfired,
            // since a resume of it (B36) is the same Agent; nothing is sent to a `done` Agent.
            if kind_of(&nodes, &wake.waiter).is_none() {
                if let Err(err) = self.messages.drop_wakes_of(&wake.waiter) {
                    log::warn!("rupd: wake: not dropped: {}", err);
                }
                continue;
            }
            fired.extend(
                self.decide(&mut gate, wake, std::slice::from_ref(&event), &nodes)
                    .await,
            );
        }
        if !attention_due {
            return;
        }
        let Some(status) = status else { return };
        let Some(child) = nodes.iter().find(|node| node.id == status.id) else {
            return;
        };
        // A7494b: a nested Mode asks the user, never its parent, so no push reaches the parent.
        if child.mode_prompt().is_some() {
            return;
        }
        let Some(parent) = child.parent.clone() else {
            return;
        };
        let told_by_wake = fired
            .iter()
            .any(|f| f.waiter == parent && f.ids.contains(&status.id));
        if told_by_wake || !nodes.iter().any(|node| node.id == parent && is_agent(node)) {
            return;
        }
        let Ok(state) = self.reader.load_state().await else {
            return;
        };
        if let Some(entry) = self.digests.entry_of_state(&status.id, &state, true)
            && !self
                .digests
                .repeats_last_note(&parent, &status.id, status.status.kind)
            && let Err(err) = self.messages.note_attention(&parent, &entry).await
        {
            log::warn!("rupd: wake: note to {parent} not sent: {}", err);
        }
    }

    async fn wait_until(&self, wait: Duration, events: &mut rpc::Live) -> WakeStep {
        let sleep = tokio::time::sleep(wait);
        tokio::pin!(sleep);
        tokio::select! {
            () = &mut sleep => WakeStep::Due,
            () = self.notify.notified() => WakeStep::Notified,
            got = events.recv() => WakeStep::Event(got),
        }
    }

    async fn wait_event(&self, events: &mut rpc::Live) -> WakeStep {
        tokio::select! {
            () = self.notify.notified() => WakeStep::Notified,
            got = events.recv() => WakeStep::Event(got),
        }
    }

    /// Runs until the Bus closes, holding at most one timer for the earliest open deadline (B56b).
    pub async fn run(self, mut events: rpc::Live) {
        if let Ok(nodes) = self.reader.rail().await {
            let mut gate = self.gate.lock().await;
            for node in nodes.iter().filter(|node| is_agent(node)) {
                if let Some(status) = &node.status() {
                    gate.kinds.insert(node.id.clone(), status.kind);
                }
            }
        }
        let _clock_watch = self.clock_file.as_ref().map(|path| {
            let notify = Arc::clone(&self.notify);
            let dir = path
                .parent()
                .filter(|dir| !dir.as_os_str().is_empty())
                .unwrap_or(std::path::Path::new("."));
            agents::file_stream::shared().register(
                dir,
                agents::file_stream::Scope::Folder,
                move |_| {
                    notify.notify_one();
                },
            )
        });
        let mut deferred = HashSet::new();
        self.recover(&mut deferred).await;
        loop {
            let step = match self.earliest_due(&deferred) {
                Some(due) => {
                    let now = self.messages.now_ms();
                    if due <= now {
                        self.set_armed(None).await;
                        self.fire_due(&mut deferred).await;
                        continue;
                    }
                    let wait = Duration::from_millis(
                        due.saturating_sub(now).clamp(0, i64::MAX / 4) as u64,
                    );
                    self.set_armed(Some(due)).await;
                    self.wait_until(wait, &mut events).await
                }
                None => {
                    self.set_armed(None).await;
                    self.wait_event(&mut events).await
                }
            };
            match step {
                WakeStep::Due => {
                    self.set_armed(None).await;
                    self.fire_due(&mut deferred).await;
                }
                WakeStep::Notified => {
                    deferred.clear();
                }
                WakeStep::Event(got) => {
                    deferred.clear();
                    match got {
                        Ok(event) => self.live(event).await,
                        Err(RecvError::Lagged(_)) => self.recover(&mut deferred).await,
                        Err(RecvError::Closed) => {
                            self.set_armed(None).await;
                            return;
                        }
                    }
                }
            }
        }
    }
}

#[cfg(test)]
#[path = "wake_tests.rs"]
mod tests;
