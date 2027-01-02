use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::Arc;

use contracts::agent::{DigestEntry, RailNode, WakeParams, Woken};
use contracts::{Actor, ActorKind, Event, EventData, Kind};
use rpc::{Bus, RpcError, code};
use tokio::sync::broadcast::error::RecvError;

use crate::digest::Reader;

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

#[derive(Default)]
pub struct Gate {
    kinds: HashMap<String, Kind>,
    armed_due: Option<i64>,
}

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
    pub(crate) relist: Arc<crate::ask_holds::Relist>,
    pub clock_file: Option<PathBuf>,
    pub todos: Arc<todos::Todos>,
    pub ctx: Arc<rpc::Ctx>,
}

fn kind_of(nodes: &[RailNode], id: &str) -> Option<Kind> {
    nodes
        .iter()
        .find(|node| node.id == id && node.is_agent())
        .and_then(agents::waits::kind_apart_from_wakes)
}

fn closed_for_good(nodes: &[RailNode], id: &str) -> bool {
    kind_of(nodes, id) == Some(Kind::Done)
        && nodes
            .iter()
            .any(|node| node.id == id && node.terminal_id().is_none())
}

fn finished_of(
    nodes: &[RailNode],
    id: &str,
    owing: &HashSet<String>,
    pending_to: &HashSet<String>,
    unwritten: &HashSet<String>,
) -> bool {
    match kind_of(nodes, id) {
        Some(Kind::Idle) => !owing.contains(id) && !unwritten.contains(id),
        Some(Kind::NeedsYou) => !pending_to.contains(id),
        Some(kind) => messages::wake::finished(kind),
        None => false,
    }
}

fn label_of(nodes: &[RailNode], id: &str) -> Option<String> {
    nodes
        .iter()
        .find(|node| node.id == id && node.is_agent())
        .and_then(|node| node.status().map(|status| status.label.clone()))
}

fn minutes_in_kind(nodes: &[RailNode], id: &str, now: i64) -> u64 {
    let Some(since) = nodes
        .iter()
        .find(|node| node.id == id && node.is_agent())
        .and_then(|node| node.status().map(|status| status.since))
    else {
        return 0;
    };
    u64::try_from(now.saturating_sub(since).max(0) / 60_000).unwrap_or(0)
}

const NOT_WRITTEN: &str = "its note is not yet written";

fn why_working(labels: Vec<String>) -> String {
    match labels.iter().find(|label| label.starts_with("waiting on ")) {
        Some(label) => format!("already working, {label}"),
        None => "already working".to_owned(),
    }
}

impl Waker {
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
                format!("{} is named twice", self.agents.rail_name(repeated).await?),
            ));
        }
        if ids.contains(&caller.id) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "an Agent cannot wait on itself",
            ));
        }
        let mut gate = self.gate.lock().await;
        let head = self.bus.subscribe_after(Default::default())?.head();
        let nodes = self.reader.rail().await?;
        if ids.iter().any(|id| kind_of(&nodes, id).is_none()) {
            return Err(RpcError::not_found("an Agent that is gone"));
        }
        let owing = self.agents.owing_first_turn().await?;
        let pending_to = self.messages.receivers_holding(&caller.id)?;
        let unwritten = self.messages.receivers_unwritten(&caller.id)?;
        let present: Vec<String> = ids
            .iter()
            .filter(|id| finished_of(&nodes, id, &owing, &pending_to, &unwritten))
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
        self.decide(&mut gate, wake, &replay, &nodes, false).await;
        let fired = self.messages.wake(id)?.is_none();
        drop(gate);
        if !fired {
            self.notify.notify_one();
        }
        self.relist.listed().await;
        let why = (!fired).then(|| {
            if ids
                .iter()
                .any(|id| kind_of(&nodes, id) == Some(Kind::Idle) && unwritten.contains(id))
            {
                NOT_WRITTEN.to_owned()
            } else {
                why_working(ids.iter().filter_map(|id| label_of(&nodes, id)).collect())
            }
        });
        Ok(Woken { id, fired, why })
    }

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

    async fn decide(
        &self,
        _gate: &mut Gate,
        mut wake: messages::wake::Wake,
        events: &[Event],
        nodes: &[RailNode],
        live: bool,
    ) -> Option<Fired> {
        let before = (wake.finished.clone(), wake.seen);
        let owing = self.agents.owing_first_turn().await.unwrap_or_default();
        let pending_to = self
            .messages
            .receivers_holding(&wake.waiter)
            .unwrap_or_default();
        let unwritten = self
            .messages
            .receivers_unwritten(&wake.waiter)
            .unwrap_or_default();
        for event in events {
            if let Some(seq) = event.seq {
                wake.seen = wake.seen.max(seq);
            }
            if let EventData::AgentStatus(status) = &event.data
                && wake.ids.contains(&status.id)
                && messages::wake::finished(status.status.kind)
                && !(status.status.kind == Kind::Idle
                    && (owing.contains(&status.id) || unwritten.contains(&status.id)))
                && !(status.status.kind == Kind::NeedsYou && pending_to.contains(&status.id))
                && !(live && kind_of(nodes, &status.id) == Some(Kind::Working))
                && !wake.finished.contains(&status.id)
            {
                wake.finished.push(status.id.clone());
            }
        }
        for id in wake.ids.clone() {
            let finished = kind_of(nodes, &id).is_none()
                || finished_of(nodes, &id, &owing, &pending_to, &unwritten);
            if finished && !wake.finished.contains(&id) {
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
        if closed_for_good(nodes, &wake.waiter) {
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
        let mut entries = Vec::new();
        let mut failed = None;
        for id in &wake.ids {
            match self.entry(id, &state).await {
                Ok(entry) => entries.push(entry),
                Err(err) => {
                    failed = Some(err);
                    break;
                }
            }
        }
        let entries = match failed.map_or(Ok(entries), Err) {
            Ok(entries) => entries,
            Err(err) => {
                log::warn!("rupd: wake: not fired: {err}");
                return None;
            }
        };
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

    async fn entry(
        &self,
        id: &str,
        state: &messages::digest::DigestState,
    ) -> Result<DigestEntry, RpcError> {
        if let Some(entry) = self.digests.entry_of_state(id, state, false) {
            return Ok(entry);
        }
        Ok(DigestEntry {
            name: self.agents.rail_name(id).await?,
            kind: Kind::Done,
            earlier: Vec::new(),
            answered: false,
            last: String::new(),
            todos: 0,
            link: None,
            pads: Vec::new(),
        })
    }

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
        if closed_for_good(nodes, &wake.waiter) {
            return false;
        }
        let state = match self.reader.load_state().await {
            Ok(state) => state,
            Err(err) => {
                log::warn!("rupd: wake: deadline not fired: {err}");
                return false;
            }
        };
        let mut entries = Vec::new();
        let mut failed = None;
        for id in &wake.ids {
            match self.entry(id, &state).await {
                Ok(entry) => entries.push((entry, minutes_in_kind(nodes, id, now))),
                Err(err) => {
                    failed = Some(err);
                    break;
                }
            }
        }
        let entries = match failed.map_or(Ok(entries), Err) {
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
        if self
            .decide(gate, wake, &replay, nodes, false)
            .await
            .is_some()
        {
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

    fn earliest_kill(&self) -> Option<i64> {
        self.todos
            .unfired_kills()
            .ok()?
            .iter()
            .filter_map(|kill| crate::kill::starts_at(&kill.kill_on))
            .min()
    }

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
                        .any(|node| node.id == owner.id && node.is_agent())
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
                .decide(&mut gate, wake, &replay, &nodes, false)
                .await
                .is_none()
                && due_at.is_none()
                && let Err(err) = self.messages.assign_missing_due(id)
            {
                log::warn!("rupd: wake: due time not set: {err}");
            }
        }
    }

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
            if kind_of(&nodes, &wake.waiter).is_none() {
                if let Err(err) = self.messages.drop_wakes_of(&wake.waiter) {
                    log::warn!("rupd: wake: not dropped: {}", err);
                }
                continue;
            }
            fired.extend(
                self.decide(&mut gate, wake, std::slice::from_ref(&event), &nodes, true)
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
        if child.mode_prompt().is_some() {
            return;
        }
        let Some(parent) = child.parent.clone() else {
            return;
        };
        let told_by_wake = fired
            .iter()
            .any(|f| f.waiter == parent && f.ids.contains(&status.id));
        if told_by_wake
            || !nodes
                .iter()
                .any(|node| node.id == parent && node.is_agent())
        {
            return;
        }
        let Ok(state) = self.reader.load_state().await else {
            return;
        };
        let unheard = self.digests.has_unheard_report(&parent, &status.id, &state);
        if let Some(entry) = self.digests.entry_of_state(&status.id, &state, true)
            && (!self
                .digests
                .repeats_last_note(&parent, &status.id, status.status.kind)
                || unheard)
            && let Err(err) = self
                .messages
                .note_attention(&parent, &status.id, &entry)
                .await
        {
            log::warn!("rupd: wake: note to {parent} not sent: {}", err);
        }
    }

    async fn wait_until(&self, due: i64, events: &mut rpc::Live) -> WakeStep {
        tokio::select! {
            () = agents::wait_for_clock(|| self.messages.now_ms(), due) => WakeStep::Due,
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

    pub async fn run(self, mut events: rpc::Live) {
        if let Ok(nodes) = self.reader.rail().await {
            let mut gate = self.gate.lock().await;
            for node in nodes.iter().filter(|node| node.is_agent()) {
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
                    if due <= self.messages.now_ms() {
                        self.set_armed(None).await;
                        self.fire_due(&mut deferred).await;
                        continue;
                    }
                    self.set_armed(Some(due)).await;
                    self.wait_until(due, &mut events).await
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
