//! B19 to B21, RC8901h: the Daemon folds Rail, Todo, Pad and Message events into one digest state
//! in O(1) per event — with no world snapshot, no revision cache and no 30 s rebuild — to push a
//! child's change to its Door and answer `agent.digest`.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::io::Write;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

use crate::facts::{Facts, STALL_MS};
use contracts::message::Message;
use contracts::{Actor, EventData, Kind, Verb};
use messages::digest::{DigestState, InitialInputs};
use rpc::{Bus, Ctx, Module, RpcError, code};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use tokio::sync::broadcast::error::RecvError;

/// The modules a digest reads from as the Daemon or the user, so reading changes nothing and logs
/// no Touch. Holds no snapshot and no cache (RC8901h).
#[derive(Clone)]
pub struct Reader {
    agents: Option<Arc<agents::Agents>>,
    pads: Option<Arc<pads::Pads>>,
    modules: HashMap<&'static str, Arc<dyn Module>>,
    bus: Bus,
    touches: Arc<provenance::Touches>,
    observer: Option<PathBuf>,
    project_key: String,
}

impl Reader {
    pub fn new(
        modules: &HashMap<&'static str, Arc<dyn Module>>,
        bus: Bus,
        touches: Arc<provenance::Touches>,
        observer: Option<PathBuf>,
        project_key: String,
    ) -> Self {
        let modules = ["rail", "todo", "pad", "message"]
            .iter()
            .filter_map(|name| modules.get(name).map(|module| (*name, Arc::clone(module))))
            .collect();
        Self {
            agents: None,
            pads: None,
            modules,
            bus,
            touches,
            observer,
            project_key,
        }
    }

    /// The revisions of the Rail and the Messages, or `None` when either answers none.
    pub(crate) fn revisions(&self) -> Option<[u64; 2]> {
        Some([
            self.modules.get("rail")?.revision()?,
            self.modules.get("message")?.revision()?,
        ])
    }

    pub(crate) fn with_agents(mut self, agents: Arc<agents::Agents>) -> Self {
        self.agents = Some(agents);
        self
    }

    pub(crate) fn with_pads(mut self, pads: Arc<pads::Pads>) -> Self {
        self.pads = Some(pads);
        self
    }

    pub(crate) fn last_settle_pads(&self, door: &str, since: i64) -> Option<pads::Settled> {
        self.pads.as_ref()?.last_settle(door, since).ok()
    }

    pub(crate) fn settle_pads(&self, door: &str, at: i64) -> Option<pads::Settled> {
        let ctx = Ctx {
            actor: Actor::user(),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        match self.pads.as_ref()?.settle(&ctx, door, at) {
            Ok(settled) => Some(settled),
            Err(err) => {
                log::warn!("Pads of {door} not cleared: {err}");
                None
            }
        }
    }

    pub(crate) fn agents(&self) -> Option<&Arc<agents::Agents>> {
        self.agents.as_ref()
    }

    /// B21's isolated observer acknowledges the comparison only after every push was judged.
    fn observed(&self, state: &DigestState) {
        if let Some(path) = &self.observer {
            let todos: Vec<Value> = state.todo_ids().map(|id| json!({"id": id})).collect();
            let written = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)
                .and_then(|mut file| {
                    writeln!(
                        file,
                        "{}",
                        json!({"nodes": state.nodes_in_order(), "todos": todos})
                    )
                });
            match written {
                Ok(()) => {
                    // The count keeps the log's repeat collapsing from merging acknowledgements.
                    static COMPLETED: std::sync::atomic::AtomicU64 =
                        std::sync::atomic::AtomicU64::new(0);
                    let n = COMPLETED.fetch_add(1, std::sync::atomic::Ordering::Relaxed) + 1;
                    log::warn!("rupd: digest comparison #{n} complete");
                }
                Err(err) => log::warn!("rupd: digest comparison was not acknowledged: {err}"),
            }
        }
    }

    pub async fn call<T: DeserializeOwned>(
        &self,
        namespace: &'static str,
        method: &'static str,
        params: Value,
        actor: Actor,
    ) -> Result<T, RpcError> {
        let module = self
            .modules
            .get(namespace)
            .ok_or_else(|| RpcError::internal(format!("{namespace} module is not registered")))?;
        let ctx = Ctx {
            actor,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        let value = module.call(&ctx, method, params).await?;
        serde_json::from_value(value).map_err(RpcError::internal)
    }

    /// Read the Rail fresh, with no cache.
    pub(crate) async fn rail(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        self.call("rail", "rail.tree", Value::Null, Actor::daemon())
            .await
    }

    /// Read one Pad row by name without logging a Touch (RC8901h).
    async fn pad_row(&self, name: &str) -> Result<Option<contracts::pad::PadRow>, RpcError> {
        if let Some(pads) = &self.pads {
            return Ok(pads.get(name)?.map(Into::into));
        }
        match self
            .call::<contracts::pad::PadRow>(
                "pad",
                "pad.row",
                json!({"name": name}),
                Actor::daemon(),
            )
            .await
        {
            Ok(row) => Ok(Some(row)),
            Err(err) if err.code == code::NOT_FOUND => Ok(None),
            Err(err) => Err(err),
        }
    }

    /// Fresh full build of [`DigestState`] from the stores (startup, lag recovery, explicit
    /// `agent.digest`, Wake fire, and fresh-build verification).
    pub(crate) async fn load_state(&self) -> Result<DigestState, RpcError> {
        let daemon = Actor::daemon;
        // A Stop records a turn's final text and moves its Status in one step. The text is read
        // before the Rail, so the Rail is never older than the text read with it: a `working`
        // child never carries the `last` of the turn that just ended, which B35 would keep as its
        // entry because the `idle` that follows changes nothing.
        let completed = self
            .agents
            .as_ref()
            .map_or_else(HashMap::new, |agents| agents.completed_text());
        let nodes = self.rail().await?;
        let todos: Vec<contracts::todo::TodoRow> = self
            .call("todo", "todo.list", Value::Null, daemon())
            .await?;
        let pads: Vec<contracts::pad::PadRow> =
            self.call("pad", "pad.list", Value::Null, daemon()).await?;
        let mut touches = Vec::new();
        for pad in &pads {
            touches.extend(
                self.touches
                    .history(&format!("pad:{}", pad.name))
                    .map_err(RpcError::internal)?,
            );
        }
        // The user sees every Message; `message.list` shows the Daemon only its own.
        let messages: Vec<Message> = self
            .call("message", "message.list", json!({}), Actor::user())
            .await?;
        let undelivered = self
            .agents
            .as_ref()
            .map_or_else(HashMap::new, |agents| agents.undelivered_prompts());
        let stalled = self
            .agents
            .as_ref()
            .map_or_else(HashSet::new, |agents| agents.stalled(STALL_MS));
        let compactions = self
            .agents
            .as_ref()
            .map_or_else(HashMap::new, |agents| agents.compactions());
        Ok(DigestState::build(InitialInputs {
            nodes: &nodes,
            todos: &todos,
            pads: &pads,
            touches: &touches,
            messages: &messages,
            completed,
            undelivered,
            stalled,
            compactions,
            project_key: self.project_key.clone(),
        }))
    }
}

/// Event-folded digest driver: seeds once from the stores, then folds each event in O(1) without
/// rebuilding a snapshot or running a 30 s timer.
pub(crate) struct Fold {
    state: DigestState,
    facts: Facts,
    compactions_rev: u64,
    undelivered_rev: u64,
    quiet_doors: HashSet<String>,
}

impl Fold {
    pub(crate) async fn seed(reader: &Reader) -> Result<Self, RpcError> {
        let compactions_rev = reader
            .agents()
            .map_or(0, |agents| agents.compactions_revision());
        let undelivered_rev = reader
            .agents()
            .map_or(0, |agents| agents.undelivered_revision());
        let state = reader.load_state().await?;
        Ok(Self {
            state,
            facts: Facts::default(),
            compactions_rev,
            undelivered_rev,
            quiet_doors: HashSet::new(),
        })
    }

    #[cfg(test)]
    pub(crate) fn state(&self) -> &DigestState {
        &self.state
    }

    /// Full comparison after startup (when `door_told` already holds facts) or bus lag.
    pub(crate) async fn resync(
        &mut self,
        reader: &Reader,
        messages: &messages::Messages,
        seen: &messages::digest::Seen,
        settlements: &crate::settlement::Settlements,
        reload: bool,
    ) -> Result<Option<Duration>, RpcError> {
        let _busy = rpc::busy::pass("push_once");
        if reload {
            self.compactions_rev = reader
                .agents()
                .map_or(0, |agents| agents.compactions_revision());
            self.undelivered_rev = reader
                .agents()
                .map_or(0, |agents| agents.undelivered_revision());
            self.state = reader.load_state().await?;
        }
        messages.push_changes_state(seen, &self.state).await;
        let quiet = crate::settlement::settle_all(reader, messages, settlements, &self.state).await;
        self.facts.publish_all(reader, &self.state).await;
        reader.observed(&self.state);
        Ok(self.record_quiet(quiet)).map(|wait| soonest(wait, self.fact_retry()))
    }

    /// Settle only the Doors whose quiet deadline just elapsed.
    pub(crate) async fn settle_quiet(
        &mut self,
        reader: &Reader,
        messages: &messages::Messages,
        settlements: &crate::settlement::Settlements,
    ) -> Option<Duration> {
        let _busy = rpc::busy::pass("push_once");
        let doors: Vec<String> = self.quiet_doors.drain().collect();
        let quiet =
            crate::settlement::settle_doors(reader, messages, settlements, &self.state, &doors)
                .await;
        let failed = self.facts.failed();
        if !failed.is_empty() {
            let refs: Vec<&str> = failed.iter().map(String::as_str).collect();
            self.facts.publish_for(reader, &self.state, &refs).await;
        }
        reader.observed(&self.state);
        soonest(self.record_quiet(quiet), self.fact_retry())
    }

    /// A fact its Door refused is offered again after this wait, since no event follows a refusal.
    fn fact_retry(&self) -> Option<Duration> {
        (!self.facts.failed().is_empty()).then_some(FACT_RETRY)
    }

    /// RC8901h: fold one Bus event into `state` in O(1), push only affected children, settle only
    /// affected Doors, and publish facts only for affected children.
    pub(crate) async fn apply_event(
        &mut self,
        reader: &Reader,
        messages: &messages::Messages,
        seen: &messages::digest::Seen,
        settlements: &crate::settlement::Settlements,
        data: &EventData,
    ) -> Result<Option<Duration>, RpcError> {
        let _busy = rpc::busy::pass("push_once");
        let mut digest_children: Vec<String> = Vec::new();
        let mut fact_children: Vec<String> = Vec::new();
        let mut removed_pairs: Vec<(String, String)> = Vec::new();
        let mut settle_doors: Vec<String> = Vec::new();

        match data {
            EventData::TodoCreated(todo)
            | EventData::TodoUpdated(todo)
            | EventData::TodoRestored(todo) => {
                let delta = self.state.fold_todo_upsert(todo);
                digest_children = delta.digest_children;
                fact_children = delta.fact_children;
            }
            EventData::TodoDeleted(todo) => {
                let delta = self.state.fold_todo_delete(todo.id);
                digest_children = delta.digest_children;
                fact_children = delta.fact_children;
            }
            EventData::PadChanged(pad) => {
                digest_children = self.fold_pad_read(reader, &pad.name).await?;
            }
            EventData::PadRenamed {
                name,
                previous_name,
                ..
            } => {
                digest_children = self.state.fold_pad_delete(previous_name);
                for writer in self.fold_pad_read(reader, name).await? {
                    push_unique(&mut digest_children, &writer);
                }
            }
            EventData::PadDeleted(pad) => {
                digest_children = self.state.fold_pad_delete(&pad.name);
            }
            EventData::MessageSent(message) => {
                self.state.fold_message(message);
            }
            EventData::MessageDelivered(message) | EventData::MessageDropped(message) => {
                self.state.fold_message(message);
                settle_doors = self.state.ancestor_doors(&message.to);
            }
            EventData::AgentStatus(status) => {
                if self.state.fold_agent_status(status) {
                    if let Some(agents) = reader.agents() {
                        // Preserve B35: never pull a newer Stop's text into an earlier Working status.
                        if status.status.kind != Kind::Working {
                            self.state
                                .set_completed(&status.id, agents.completed_text_of(&status.id));
                        }
                        self.state
                            .set_compactions(&status.id, agents.compactions_of(&status.id));
                        self.state
                            .set_stalled(&status.id, agents.is_stalled(&status.id, STALL_MS));
                    }
                    digest_children.push(status.id.clone());
                    fact_children.push(status.id.clone());
                    settle_doors = self.state.ancestor_doors(&status.id);
                } else {
                    self.fold_rail_refresh(
                        reader,
                        &mut digest_children,
                        &mut fact_children,
                        &mut removed_pairs,
                        &mut settle_doors,
                    )
                    .await?;
                }
            }
            EventData::AgentCompleted(completion) => {
                if let Some(agents) = reader.agents() {
                    self.state.set_completed(
                        &completion.maker,
                        agents.completed_text_of(&completion.maker),
                    );
                }
                digest_children.push(completion.maker.clone());
            }
            EventData::RailRenamed { id, name } => {
                self.state.fold_rail_renamed(id, name);
            }
            EventData::RailNodesChanged(nodes) => {
                for node in nodes {
                    if let Some(agents) = reader.agents() {
                        self.state
                            .set_compactions(&node.id, agents.compactions_of(&node.id));
                        self.state
                            .set_stalled(&node.id, agents.is_stalled(&node.id, STALL_MS));
                    }
                    push_unique(&mut digest_children, &node.id);
                    push_unique(&mut fact_children, &node.id);
                    for door in self.state.ancestor_doors(&node.id) {
                        push_unique(&mut settle_doors, &door);
                    }
                }
            }
            EventData::RailChanged => {
                self.fold_rail_refresh(
                    reader,
                    &mut digest_children,
                    &mut fact_children,
                    &mut removed_pairs,
                    &mut settle_doors,
                )
                .await?;
            }
            _ => return Ok(None),
        }

        // O(1) adapter-side checks for signals that emit no Bus event of their own (PostCompact,
        // instruction refusal, clock-driven stall crossing STALL_MS).
        if let Some(agents) = reader.agents() {
            let comp_rev = agents.compactions_revision();
            if comp_rev != self.compactions_rev {
                self.compactions_rev = comp_rev;
                let changed = self.state.replace_compactions(agents.compactions());
                self.facts.prune_compactions(self.state.compactions());
                for id in changed {
                    push_unique(&mut fact_children, &id);
                }
            }
            let undel_rev = agents.undelivered_revision();
            if undel_rev != self.undelivered_rev {
                self.undelivered_rev = undel_rev;
                let changed = self.state.replace_undelivered(agents.undelivered_prompts());
                for id in changed {
                    push_unique(&mut digest_children, &id);
                    push_unique(&mut fact_children, &id);
                }
            }
            let any_stalled = agents.has_stalled(STALL_MS);
            if any_stalled || !self.state.stalled().is_empty() {
                let next = if any_stalled {
                    agents.stalled(STALL_MS)
                } else {
                    HashSet::new()
                };
                for id in &next {
                    if !self.state.stalled().contains(id) {
                        push_unique(&mut fact_children, id);
                    }
                }
                self.state.replace_stalled(next);
                self.facts.prune_stalled(self.state.stalled());
            }
        }

        if !digest_children.is_empty() || !removed_pairs.is_empty() {
            let child_refs: Vec<&str> = digest_children.iter().map(String::as_str).collect();
            messages
                .push_changes_for(seen, &self.state, &child_refs, &removed_pairs)
                .await;
        }
        let quiet = if settle_doors.is_empty() {
            None
        } else {
            let waited = crate::settlement::settle_doors(
                reader,
                messages,
                settlements,
                &self.state,
                &settle_doors,
            )
            .await;
            self.record_quiet(waited)
        };
        if !fact_children.is_empty() {
            let fact_refs: Vec<&str> = fact_children.iter().map(String::as_str).collect();
            self.facts
                .publish_for(reader, &self.state, &fact_refs)
                .await;
        }
        reader.observed(&self.state);
        Ok(soonest(quiet, self.fact_retry()))
    }

    async fn fold_pad_read(
        &mut self,
        reader: &Reader,
        name: &str,
    ) -> Result<Vec<String>, RpcError> {
        let Some(row) = reader.pad_row(name).await? else {
            return Ok(self.state.fold_pad_delete(name));
        };
        let touches = reader
            .touches
            .history(&format!("pad:{name}"))
            .map_err(RpcError::internal)?;
        let writers: BTreeSet<String> = touches
            .into_iter()
            .filter(|touch| touch.verb == Verb::Wrote)
            .map(|touch| touch.actor.id)
            .collect();
        Ok(self
            .state
            .fold_pad_upsert(&row.name, row.updated_at, writers))
    }

    async fn fold_rail_refresh(
        &mut self,
        reader: &Reader,
        digest_children: &mut Vec<String>,
        fact_children: &mut Vec<String>,
        removed_pairs: &mut Vec<(String, String)>,
        settle_doors: &mut Vec<String>,
    ) -> Result<(), RpcError> {
        let delta = self.state.replace_rail(reader.rail().await?);
        if let Some(agents) = reader.agents() {
            for id in &delta.changed_children {
                self.state.set_completed(id, agents.completed_text_of(id));
                self.state.set_compactions(id, agents.compactions_of(id));
                self.state.set_stalled(id, agents.is_stalled(id, STALL_MS));
            }
        }
        for id in delta.changed_children {
            push_unique(digest_children, &id);
            push_unique(fact_children, &id);
        }
        removed_pairs.extend(delta.removed_pairs);
        for door in delta.affected_doors {
            push_unique(settle_doors, &door);
        }
        Ok(())
    }

    fn record_quiet(&mut self, wait: Option<crate::settlement::QuietWait>) -> Option<Duration> {
        let wait = wait?;
        self.quiet_doors.extend(wait.doors);
        Some(wait.wait)
    }
}

/// How long a refused fact waits before it is offered again.
const FACT_RETRY: Duration = Duration::from_millis(500);

fn soonest(a: Option<Duration>, b: Option<Duration>) -> Option<Duration> {
    match (a, b) {
        (Some(a), Some(b)) => Some(a.min(b)),
        (a, b) => a.or(b),
    }
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|have| have == value) {
        list.push(value.to_owned());
    }
}

/// B21, RC8901h: whether `data` folds into the digest state.
fn moves_an_entry(data: &EventData) -> bool {
    matches!(
        data,
        EventData::AgentStatus(_)
            | EventData::AgentCompleted(_)
            | EventData::TodoCreated(_)
            | EventData::TodoUpdated(_)
            | EventData::TodoRestored(_)
            | EventData::TodoDeleted(_)
            | EventData::PadChanged(_)
            | EventData::PadRenamed { .. }
            | EventData::PadDeleted(_)
            | EventData::RailChanged
            | EventData::RailRenamed { .. }
            | EventData::RailNodesChanged(_)
            | EventData::MessageSent(_)
            | EventData::MessageDelivered(_)
            | EventData::MessageDropped(_)
    )
}

/// B21, RC8901h: on each event that changes the digest state, fold that event into the parts and
/// push any affected child's entry to its Door. Runs until the Bus closes; no 30 s rebuild runs.
pub async fn push_changes(
    reader: Reader,
    messages: Arc<messages::Messages>,
    seen: Arc<messages::digest::Seen>,
    settlements: Arc<crate::settlement::Settlements>,
    tell: Option<Arc<crate::workstream_state::Tell>>,
    mut events: rpc::Live,
) {
    // DCL4: a change told before the Daemon ended and never queued is queued now, once; the
    // ledger's write removes its intent.
    for intent in seen.intents() {
        for _ in 0..intent.weight {
            messages
                .push_digest(&intent.door, &intent.child, &intent.entry, intent.waking)
                .await;
        }
    }
    // DCL10: a stored told book is compared with the Rail, so a fact told before the stop stays
    // told and one changed while stopped is queued once. With none, what is there is not news:
    // record it as told before the first event is judged.
    let mut fold = match Fold::seed(&reader).await {
        Ok(fold) => fold,
        Err(err) => {
            log::warn!("rupd: digest seed failed: {err}");
            Fold {
                state: DigestState::default(),
                facts: Facts::default(),
                compactions_rev: 0,
                undelivered_rev: 0,
                quiet_doors: HashSet::new(),
            }
        }
    };
    let mut quiet: Option<tokio::time::Instant> = None;
    if seen.has_told() {
        match fold
            .resync(&reader, &messages, &seen, &settlements, false)
            .await
        {
            Ok(wait) => quiet = wait.map(|wait| tokio::time::Instant::now() + wait),
            Err(err) => log::warn!("rupd: digest push failed: {err}"),
        }
    } else {
        seen.baseline_state(&fold.state);
        reader.observed(&fold.state);
    }
    // DCL6: a Door's quiet period ends here, so its settled note does not wait for an event. No
    // periodic rebuild timer runs when nothing changes (RC8901h).
    loop {
        enum Wake {
            Quiet,
            Event(EventData),
            Lagged,
        }
        let wake = tokio::select! {
            () = async {
                tokio::time::sleep_until(quiet.unwrap_or_else(tokio::time::Instant::now)).await
            }, if quiet.is_some() => Wake::Quiet,
            received = events.recv() => match received {
                Ok(event) if moves_an_entry(&event.data) => Wake::Event(event.data),
                Ok(_) => continue,
                Err(RecvError::Lagged(_)) => Wake::Lagged,
                Err(RecvError::Closed) => return,
            },
        };
        let next_wait = match wake {
            Wake::Quiet => {
                quiet = None;
                Ok(fold.settle_quiet(&reader, &messages, &settlements).await)
            }
            Wake::Event(data) => {
                fold.apply_event(&reader, &messages, &seen, &settlements, &data)
                    .await
            }
            Wake::Lagged => {
                fold.resync(&reader, &messages, &seen, &settlements, true)
                    .await
            }
        };
        match next_wait {
            Ok(Some(wait)) => {
                let deadline = tokio::time::Instant::now() + wait;
                quiet = Some(quiet.map_or(deadline, |existing| existing.min(deadline)));
            }
            Ok(None) => {}
            Err(err) => log::warn!("rupd: digest push failed: {err}"),
        }
        // U6243a: a push moves a waiting count and sends no event, so the pass that read the
        // count before it lands is asked to read again.
        if let Some(tell) = &tell {
            tell.recheck.notify_one();
        }
    }
}

#[cfg(test)]
mod tests {
    use parking_lot::Mutex;
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::time::Duration;

    use async_trait::async_trait;

    use super::*;

    struct Pads {
        listed: Mutex<Vec<contracts::pad::PadRow>>,
        list_calls: AtomicUsize,
    }

    #[async_trait]
    impl Module for Pads {
        fn namespaces(&self) -> &'static [&'static str] {
            &["pad"]
        }

        async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
            assert_eq!(method, "pad.list");
            self.list_calls.fetch_add(1, Ordering::SeqCst);
            rpc::reply(&*self.listed.lock())
        }
    }

    #[tokio::test]
    async fn a34_pad_deleted_refreshes_the_digests_pad_snapshot() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = crate::Daemon::open(&dir.path().join("data")).unwrap().0;
        let pads = Arc::new(Pads {
            listed: Mutex::new(vec![contracts::pad::PadRow {
                incarnation: "1".into(),
                name: "plan".into(),
                updated_at: 0,
                revision: 1,
                home: None,
                visibility: contracts::agent::RailVisibility::Shown,
                creator: contracts::Actor::user(),
                need: None,
                kept: false,
            }]),
            list_calls: AtomicUsize::new(0),
        });
        let mut modules = daemon.modules.clone();
        modules.insert("pad", pads.clone());
        let bus = Bus::new();
        let reader = Reader::new(
            &modules,
            bus.clone(),
            daemon.touches.clone(),
            None,
            String::new(),
        );
        let mut fold = Fold::seed(&reader).await.unwrap();
        assert!(fold.state().pad_exists("plan"));
        assert_eq!(pads.list_calls.load(Ordering::SeqCst), 1);

        let messages = daemon.sender.get().unwrap();
        let seen = messages::digest::Seen::default();
        let settlements = crate::settlement::Settlements::in_memory().unwrap();
        fold.apply_event(
            &reader,
            messages,
            &seen,
            &settlements,
            &EventData::PadDeleted(contracts::pad::PadName {
                name: "plan".into(),
            }),
        )
        .await
        .unwrap();
        assert!(!fold.state().pad_exists("plan"));
        assert_eq!(
            pads.list_calls.load(Ordering::SeqCst),
            1,
            "pad.deleted folds directly without re-listing Pads"
        );
    }

    /// One Daemon life on a runtime of its own: dropping it ends every task at its next await
    /// with nothing flushed, as a kill does, while storage keeps what was committed.
    struct Life {
        rt: tokio::runtime::Runtime,
        daemon: crate::Daemon,
        state: Arc<crate::test_support::ReplyState>,
        killed: Arc<tokio::sync::Notify>,
        messages: Arc<messages::Messages>,
    }

    impl Life {
        /// The Door "1" with `children` children, idle, `kill_at` naming the Messages operation
        /// at which the life ends.
        fn open(
            dir: &std::path::Path,
            clock: &Arc<std::sync::atomic::AtomicI64>,
            kill_at: Option<&'static str>,
            children: usize,
        ) -> Self {
            use std::sync::atomic::AtomicBool;
            let rt = tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap();
            let _entered = rt.enter();
            let killed = Arc::new(tokio::sync::Notify::new());
            let (hook, armed) = (Arc::clone(&killed), AtomicBool::new(true));
            let clock = Arc::clone(clock);
            let (daemon, _watchers, state, messages) = crate::test_support::reply_daemon_with(
                dir,
                true,
                Arc::new(move || clock.load(Ordering::SeqCst)),
                Arc::new(move |op| {
                    if Some(op) == kill_at && armed.swap(false, Ordering::SeqCst) {
                        hook.notify_one();
                        std::panic::resume_unwind(Box::new("killed"));
                    }
                    Ok(())
                }),
            );
            tokio::spawn(push_changes(
                daemon.reader(),
                Arc::clone(&messages),
                Arc::clone(&daemon.digests),
                Arc::new(crate::settlement::Settlements::in_memory().unwrap()),
                None,
                daemon.bus.subscribe(),
            ));
            let life = Self {
                rt,
                daemon,
                state,
                killed,
                messages,
            };
            life.state.status("1", contracts::Kind::Idle);
            life.add_children(0, children);
            life
        }

        fn add_children(&self, from: usize, to: usize) {
            let mut nodes = self.state.nodes.lock();
            for i in from..to {
                let mut node = nodes[1].clone();
                node.id = format!("c{i}");
                node.name = node.id.clone();
                node.parent = Some("1".into());
                if let Some(door) = node.door_mut() {
                    door.terminal_id = Some(format!("t-c{i}"));
                }
                // An error is news: a quiet digest would wait in the inbox queue unwritten (B5168f).
                node.door_mut().unwrap().status = Some(contracts::Status {
                    kind: contracts::Kind::Error,
                    label: String::new(),
                    since: 0,
                    finished: "0".into(),
                    waiting: None,
                });
                nodes.push(node);
            }
        }

        fn told_rows(&self) -> i64 {
            rusqlite::Connection::open(self.daemon.project.join("project.db"))
                .unwrap()
                .query_row("SELECT count(*) FROM door_told", [], |row| row.get(0))
                .unwrap()
        }

        /// What the Door's digests account for: each kept digest weighs the changes it holds.
        async fn accounted(&self) -> u32 {
            // Not through `dispatch`, which would start the Daemon's own push watcher beside this one.
            let listed = self
                .messages
                .call(
                    &self.daemon.ctx(Actor::user()),
                    "message.list",
                    json!({"to":"1"}),
                )
                .await
                .unwrap();
            // A rollup or merge states its count first; a plain push stands for one; `None`: no digest.
            let weight = |m: &Value| -> Option<u32> {
                let body = m["body"].as_str()?.strip_prefix("[digest] ")?;
                Some(
                    body.strip_prefix('[')
                        .and_then(|head| head.split(' ').next()?.parse().ok())
                        .unwrap_or(1),
                )
            };
            let digests = listed.as_array().unwrap();
            let live: u32 = digests
                .iter()
                .filter(|m| m["status"] != "dropped")
                .filter_map(weight)
                .sum();
            // `waiting_counts` weighs a pending Message that is no digest as one.
            let pending: u32 = digests
                .iter()
                .filter(|m| m["status"] == "pending")
                .map(|m| weight(m).unwrap_or(1))
                .sum();
            // DTC2: a quiet change waits in the ledger for the Door's next turn; it is accounted for.
            let waiting = self
                .messages
                .waiting_counts()
                .await
                .unwrap()
                .get("1")
                .copied()
                .unwrap_or(0);
            live + waiting.saturating_sub(pending)
        }
    }

    /// DCL4: a Daemon killed at each delivery boundary of a burst recovers every child fact once,
    /// with no event after the reopen.
    #[test]
    fn dcl4_burst_crash_at_each_delivery_boundary_replays_all_facts() {
        use std::sync::atomic::AtomicI64;
        const FACTS: usize = 100;
        // (a) told, not queued; (b) queued, not written to the inbox; (c) written, no receipt.
        for kill_at in [Some("push.queue"), Some("push"), None] {
            let dir = tempfile::tempdir().unwrap();
            let clock = Arc::new(AtomicI64::new(1000));
            // The first life records `c0` as told: a later start then compares with it.
            let first = Life::open(dir.path(), &clock, None, 1);
            first.rt.block_on(async {
                while first.told_rows() == 0 {
                    tokio::task::yield_now().await;
                }
            });
            drop(first.rt);
            drop(first.daemon);
            // The stored facts arrive in a life that is killed while it delivers them.
            let second = Life::open(dir.path(), &clock, kill_at, 1);
            second.add_children(1, FACTS + 1);
            second.rt.block_on(async {
                // DTC2: the changes are quiet, so a Message the Door takes carries them out.
                if kill_at != Some("push.queue") {
                    second
                        .messages
                        .call(
                            &second.daemon.ctx(Actor::user()),
                            "message.send",
                            json!({"to":"1","kind":"note","body":"wake"}),
                        )
                        .await
                        .unwrap();
                }
                let reached = tokio::time::timeout(Duration::from_secs(5), async {
                    match kill_at {
                        Some("push.queue") => second.killed.notified().await,
                        // The Door's next idle takes the pending digests to its inbox.
                        _ => loop {
                            second.state.status("1", contracts::Kind::Working);
                            second.state.status("1", contracts::Kind::Idle);
                            let reached = async {
                                match kill_at {
                                    Some(_) => second.killed.notified().await,
                                    None => second.state.written.notified().await,
                                }
                            };
                            if tokio::time::timeout(Duration::from_millis(50), reached)
                                .await
                                .is_ok()
                            {
                                break;
                            }
                        },
                    }
                })
                .await;
                reached.unwrap_or_else(|_| {
                    panic!("the life reaches its delivery boundary at {kill_at:?}")
                });
            });
            drop(second.rt);
            drop(second.daemon);
            // The same Project reopens and no event follows: its start recovers every fact.
            let third = Life::open(dir.path(), &clock, None, FACTS + 1);
            let accounted = third.rt.block_on(async {
                tokio::time::timeout(Duration::from_secs(5), async {
                    loop {
                        clock.fetch_add(60_001, Ordering::SeqCst);
                        let total = third.accounted().await;
                        if total >= u32::try_from(FACTS).unwrap() {
                            break total;
                        }
                        tokio::task::yield_now().await;
                    }
                })
                .await
                .unwrap_or(0)
            });
            assert_eq!(accounted, 100, "kill at {kill_at:?}");
            // Further passes duplicate nothing.
            third.rt.block_on(async {
                clock.fetch_add(60_001, Ordering::SeqCst);
                for _ in 0..1000 {
                    tokio::task::yield_now().await;
                }
                assert_eq!(third.accounted().await, 100, "kill at {kill_at:?} repeated");
            });
        }
    }
}
