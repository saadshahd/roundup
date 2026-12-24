use std::collections::BTreeSet;
use std::sync::PoisonError;
use std::sync::atomic::{AtomicI64, AtomicU64, Ordering};

use super::*;
use crate::id::AgentId;
use contracts::agent::{Ordinal, Role};

/// State the Terminal watchers and the RPC calls share.
/// A33: an `idle` Status of an Agent that waits on blocker `wait` reads `blocked`; every other
/// Kind keeps its own.
pub(super) fn waiting_on(status: &Status, wait: Option<u32>) -> Status {
    match (status.kind, wait) {
        (Kind::Idle, Some(blocker)) => Status {
            kind: Kind::Blocked,
            label: format!("waits on #{blocker}"),
            since: status.since,
            finished: status.finished.clone(),
            waiting: None,
        },
        _ => status.clone(),
    }
}

fn listed_waits(entry: Option<&Agent>, slot: Option<&Slot>) -> Vec<contracts::agent::Wait> {
    let Some(entry) = entry else {
        return Vec::new();
    };
    let mut waits = entry.facts.waits.clone();
    if let Some(Slot::Running(run)) = slot {
        waits.extend(run.view().waits.iter().cloned());
    }
    waits.extend(entry.facts.wait.map(crate::waits::todo_blocker));
    crate::waits::oldest_first(waits)
}

pub(super) fn shown_status(
    status: &Status,
    wait: Option<u32>,
    ask: Option<&crate::ask_holder::Hold>,
) -> Status {
    crate::ask_holder::shown(&waiting_on(status, wait), ask)
}

/// A guarded effect keeps Agent locks until its IO finishes. A contending async
/// worker yields its reactor duties before waiting, so Signals and effect completion
/// remain schedulable. The uncontended path and non-reactor callers need no handoff.
pub(super) fn agent_lock<T>(mutex: &Mutex<T>) -> std::sync::LockResult<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Ok(guard),
        Err(std::sync::TryLockError::Poisoned(err)) => Err(err),
        Err(std::sync::TryLockError::WouldBlock) => {
            if tokio::runtime::Handle::try_current().is_ok_and(|handle| {
                handle.runtime_flavor() == tokio::runtime::RuntimeFlavor::MultiThread
            }) {
                tokio::task::block_in_place(|| mutex.lock())
            } else {
                mutex.lock()
            }
        }
    }
}

/// `runs` under its lock; taking it by `&mut` counts as a write (OC8734a).
pub(super) struct RunsGuard<'a> {
    guard: MutexGuard<'a, HashMap<AgentId, Agent>>,
    shared: &'a Shared,
    _publish: PublishAfter<'a>,
}

pub(crate) struct PublishAfter<'a>(pub(crate) &'a Shared);

impl Drop for PublishAfter<'_> {
    fn drop(&mut self) {
        self.0.publish_if_pending();
    }
}

/// B1's cap on a Message body.
const MAX_MESSAGE_BODY_BYTES: usize = 8192;
/// A8646b: the largest drift note, so the quoted fact keeps room in the body.
const MAX_PIN_NOTE_BYTES: usize = 2048;

impl std::ops::Deref for RunsGuard<'_> {
    type Target = HashMap<AgentId, Agent>;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl std::ops::DerefMut for RunsGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.shared.rail_view.touch();
        &mut self.guard
    }
}

impl crate::agent::Runs for RunsGuard<'_> {
    fn slot(&self, id: &str) -> Option<&Slot> {
        self.guard.slot(id)
    }

    fn slot_mut(&mut self, id: &str) -> Option<&mut Slot> {
        self.shared.rail_view.touch();
        self.guard.slot_mut(id)
    }

    fn put(&mut self, id: &str, slot: Slot) {
        let quiet = match &slot {
            Slot::Running(run) if !run.ended() => run.view().quiet_since,
            _ => None,
        };
        self.shared.rail_view.set_quiet(id, quiet);
        self.shared.rail_view.touch();
        self.guard.put(id, slot);
    }

    fn take(&mut self, id: &str) -> Option<Slot> {
        self.shared.rail_view.set_quiet(id, None);
        self.shared.rail_view.touch();
        self.guard.take(id)
    }

    fn agent(&self, id: &str) -> Option<&Agent> {
        self.guard.agent(id)
    }

    fn agent_mut(&mut self, id: &str) -> Option<&mut Agent> {
        self.shared.rail_view.touch();
        self.guard.agent_mut(id)
    }

    fn forget(&mut self, id: &str) -> Option<Agent> {
        self.shared.rail_view.set_quiet(id, None);
        self.shared.rail_view.touch();
        self.guard.forget(id)
    }
}

/// Tracks active working Agents' `quiet_since` timestamps in order so stall checks are O(1)
/// when no Agent has crossed `STALL_MS`.
#[derive(Default)]
pub(super) struct QuietIndex {
    by_agent: HashMap<String, i64>,
    ordered: BTreeSet<(i64, String)>,
}

struct Queued {
    moved: u64,
    actor: Actor,
    event: EventData,
}

pub(super) struct State {
    pub(super) locks: Arc<crate::Locks>,
    pub(super) statuses: Mutex<HashMap<String, Status>>,
    /// OC8734a: how many times `runs` was taken to write or a Status was shown, which no store of
    /// `agents.db` sees.
    pub(super) moved: AtomicU64,
    /// RC8901h: bumps when a `PostCompact` raises an Agent's compaction count.
    pub(super) compactions_rev: AtomicU64,
    pub(super) view: arc_swap::ArcSwapOption<published::RailView>,
    pub(super) published: AtomicU64,
    pub(super) publishing: Mutex<()>,
    queued: Mutex<VecDeque<Queued>>,
    /// RC8901h: earliest `quiet_since` across active working runs, or `i64::MAX` when none.
    pub(super) earliest_quiet: AtomicI64,
    pub(super) quiet: Mutex<QuietIndex>,
    /// Since when an Agent without a Terminal has been `done`.
    pub(super) opened: i64,
    /// The Project's data folder (N1), where an Agent's launch record lives.
    pub(super) data_dir: PathBuf,
    pub(super) launcher: Launcher,
}

impl State {
    pub(super) fn new(opened: i64, data_dir: PathBuf, launcher: Launcher) -> Self {
        crate::model_listing::keep_in(&data_dir);
        Self {
            locks: Default::default(),
            statuses: Default::default(),
            moved: AtomicU64::new(0),
            compactions_rev: AtomicU64::new(0),
            view: arc_swap::ArcSwapOption::empty(),
            published: AtomicU64::new(u64::MAX),
            publishing: Mutex::new(()),
            queued: Default::default(),
            earliest_quiet: AtomicI64::new(i64::MAX),
            quiet: Default::default(),
            opened,
            data_dir,
            launcher,
        }
    }

    pub(super) fn touch(&self) -> u64 {
        self.moved.fetch_add(1, Ordering::SeqCst) + 1
    }

    fn queue(&self, actor: Actor, event: EventData) {
        let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
        let moved = self.touch();
        queued.push_back(Queued {
            moved,
            actor,
            event,
        });
    }

    fn send_queued(&self, bus: &Bus, published: u64) {
        let mut queued = self.queued.lock().unwrap_or_else(PoisonError::into_inner);
        while let Some(next) = queued.pop_front_if(|next| next.moved <= published) {
            bus.emit(next.actor, next.event);
        }
    }

    fn behind(&self) -> bool {
        self.moved.load(Ordering::SeqCst) != self.published.load(Ordering::SeqCst)
    }

    pub(super) fn keep_status(&self, id: &str, status: Option<Status>) {
        let mut statuses = self
            .statuses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        match status {
            Some(status) => statuses.insert(id.to_owned(), status),
            None => statuses.remove(id),
        };
        self.touch();
    }

    pub(super) fn set_quiet(&self, id: &str, quiet_since: Option<i64>) {
        let mut index = agent_lock(&self.quiet).unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(prev) = index.by_agent.remove(id) {
            index.ordered.remove(&(prev, id.to_owned()));
        }
        if let Some(at) = quiet_since {
            index.by_agent.insert(id.to_owned(), at);
            index.ordered.insert((at, id.to_owned()));
        }
        let earliest = index.ordered.first().map_or(i64::MAX, |(at, _)| *at);
        self.earliest_quiet.store(earliest, Ordering::Release);
    }
}

/// U5151d: the Status label of an Agent whose Terminal is not running, as an action.
pub(super) const TERMINAL_GONE: &str = "Terminal closed; resume or start it again";

/// U5151d: the failed Resume's Status says what to do; the RPC error keeps the evidence.
fn resume_cleanup_label(pending: bool) -> &'static str {
    match pending {
        true => "Resume failed; wait while its Terminal closes, then resume again",
        false => "Resume failed; stop its Terminal, then resume again",
    }
}

/// U3566c: the published finishes of the node a wire id names; an id that parses to no node counts `0`.
pub(super) fn finished_of(rail: &rail::Rail, wire: &str) -> Result<u64, RpcError> {
    AgentId::parse(wire).map_or(Ok(0), |id| Ok(rail.finished(id)?))
}

impl Shared {
    pub(super) fn undelivered_prompts(&self) -> HashMap<String, String> {
        self.view().undelivered.clone()
    }

    /// A33: replace the blockers Agents wait on. A running Agent whose reading changes gets a
    /// new `status_revision` and a Status event.
    pub(super) fn set_waits(&self, next: HashMap<String, u32>) {
        let mut runs = self.runs();
        for (id, agent) in runs.iter_mut() {
            let wait = next.get(&id.to_string()).copied();
            self.apply_wait_to(&id.to_string(), agent, wait);
        }
    }

    /// RC8901h: update one Agent's open blocker in O(1), without cloning or scanning every Agent.
    pub(super) fn set_wait(&self, wire: &str, wait: Option<u32>) {
        let Some(id) = AgentId::parse(wire) else {
            return;
        };
        let mut runs = self.runs();
        if let Some(agent) = runs.get_mut(&id) {
            self.apply_wait_to(wire, agent, wait);
        }
    }

    pub(super) fn set_ask_hold(&self, wire: &str, hold: Option<crate::ask_holder::Hold>) {
        let Some(id) = AgentId::parse(wire) else {
            return;
        };
        let mut runs = self.runs();
        let Some(agent) = runs.get_mut(&id) else {
            return;
        };
        let wait = agent.facts.wait;
        let before = std::mem::replace(&mut agent.facts.ask, hold);
        self.republish(wire, agent, (wait, before), (wait, agent.facts.ask.clone()));
    }

    pub(super) fn set_listed_waits(&self, mut next: HashMap<String, Vec<contracts::agent::Wait>>) {
        let mut moved = false;
        {
            let mut runs = self.runs();
            for (id, agent) in runs.iter_mut() {
                let listed = next.remove(&id.to_string()).unwrap_or_default();
                if agent.facts.waits != listed {
                    agent.facts.waits = listed;
                    moved = true;
                }
            }
        }
        if moved {
            self.bus.emit(Actor::daemon(), EventData::RailChanged);
        }
    }

    fn apply_wait_to(&self, wire: &str, agent: &mut Agent, wait: Option<u32>) {
        let before = std::mem::replace(&mut agent.facts.wait, wait);
        let ask = agent.facts.ask.clone();
        self.republish(wire, agent, (before, ask.clone()), (wait, ask));
    }

    fn republish(
        &self,
        wire: &str,
        agent: &mut Agent,
        before: (Option<u32>, Option<crate::ask_holder::Hold>),
        after: (Option<u32>, Option<crate::ask_holder::Hold>),
    ) {
        let Slot::Running(run) = &mut agent.slot else {
            return;
        };
        let Some(status) = run.view().status.as_ref() else {
            return;
        };
        let before = shown_status(status, before.0, before.1.as_ref());
        let after = shown_status(status, after.0, after.1.as_ref());
        if run.ended() || (before.kind, &before.label) == (after.kind, &after.label) {
            return;
        }
        match run.status_event(wire, after) {
            Ok(event) => self.announce(Actor::daemon(), event),
            Err(err) => log::warn!("agents: could not announce {wire}'s wait: {err}"),
        }
    }

    fn keep_transcript(&self, id: &str, conversation: &str, cwd: &Path) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (me, id, conversation, cwd) = (
            self.me.clone(),
            id.to_owned(),
            conversation.to_owned(),
            cwd.to_path_buf(),
        );
        runtime.spawn_blocking(move || {
            let Some(shared) = me.upgrade() else {
                return;
            };
            let mut moved = shared.read_transcript(&id, &conversation, &cwd);
            let Some(key) = AgentId::parse(&id) else {
                return;
            };
            let watch = {
                let runs = shared.runs();
                runs.get(&key)
                    .and_then(|agent| agent.facts.transcript.as_ref())
                    .filter(|transcript| transcript.watch.is_none())
                    .map(|transcript| transcript.read.clone())
            };
            if let Some(read) = watch {
                let (me, watched, conversation_at, cwd_at) = (
                    shared.me.clone(),
                    id.clone(),
                    conversation.clone(),
                    cwd.clone(),
                );
                let handle = shared.rail_view.launcher.watch_transcript(&read, move || {
                    if let Some(shared) = me.upgrade()
                        && shared.read_transcript(&watched, &conversation_at, &cwd_at)
                    {
                        shared.bus.emit(Actor::daemon(), EventData::RailChanged);
                    }
                });
                if let Some(agent) = shared.runs().get_mut(&key)
                    && let Some(transcript) = agent.facts.transcript.as_mut()
                    && transcript.conversation == conversation
                {
                    transcript.watch = handle;
                }
                moved |= shared.read_transcript(&id, &conversation, &cwd);
            }
            if moved {
                shared.bus.emit(Actor::daemon(), EventData::RailChanged);
            }
        });
    }

    fn read_transcript(&self, id: &str, conversation: &str, cwd: &Path) -> bool {
        let Some(key) = AgentId::parse(id) else {
            return false;
        };
        let mut work = {
            let mut runs = self.runs();
            let agent = runs.entry(key).or_insert_with(|| Agent {
                slot: Slot::Gone,
                facts: crate::agent::Facts::default(),
            });
            let transcript = agent.facts.transcript.get_or_insert_with(|| {
                crate::claude_code::overview_cache::Transcript::new(conversation)
            });
            if transcript.conversation != conversation {
                *transcript = crate::claude_code::overview_cache::Transcript::new(conversation);
            }
            if transcript.reading {
                transcript.dirty = true;
                return false;
            }
            transcript.reading = true;
            transcript.dirty = false;
            transcript.read.clone()
        };
        let mut moved = false;
        loop {
            moved |= self.rail_view.launcher.refresh_transcript(
                &mut work,
                cwd,
                conversation,
                crate::claude_code::overview_cache::LOOKUP_RETRY,
            );
            let mut runs = self.runs();
            let Some(transcript) = runs
                .get_mut(&key)
                .and_then(|agent| agent.facts.transcript.as_mut())
                .filter(|transcript| transcript.conversation == conversation)
            else {
                return moved;
            };
            transcript.read = work.clone();
            if std::mem::take(&mut transcript.dirty) {
                continue;
            }
            transcript.reading = false;
            return moved;
        }
    }

    pub(super) fn runs(&self) -> RunsGuard<'_> {
        RunsGuard {
            guard: self.rail_view.locks.take_runs(&self.runs),
            shared: self,
            _publish: PublishAfter(self),
        }
    }

    /// OC8734a: a number that rises with each write to the Rail's tables and to what the Rail
    /// shows beside them (`runs`, the shown Statuses).
    pub(super) fn revision(&self) -> Option<u64> {
        self.view().revision
    }

    pub(super) fn mark_starting(&self, wire: &str, attempt: Ordinal) {
        let since = (self.clock)();
        self.runs().put(
            wire,
            Slot::Starting {
                attempt,
                since,
                named: false,
                branch: None,
                parked: VecDeque::new(),
            },
        );
        self.events.observed.notify_waiters();
    }

    /// Every node leaving the module carries its Attempt's Status. During resume the old
    /// Terminal stays visible until acknowledgement, but its ended Status would close the new
    /// Attempt's Message receiver (B36). A node without a run is done after a Daemon reopen.
    pub(super) fn present(
        &self,
        mut node: RailNode,
        runs: &HashMap<AgentId, Agent>,
        rail: &rail::Rail,
        drafts: &HashMap<String, u32>,
        finished: u64,
    ) -> Result<RailNode, RpcError> {
        let mut ci = None;
        // A5287: the guards of `agent.makeWorkstream` and `agent.saveAsMode`.
        if let Role::Agent(agent) = &mut node.role {
            agent.can_make_workstream =
                agent.mode_prompt.is_none() && node.base.parent.is_none() && agent.door.can_resume;
            agent.can_save_as_mode = agent.mode_prompt.is_none()
                && matches!(
                    Launcher::load_lean(&self.rail_view.data_dir, &node.base.id),
                    Ok(Some(_))
                );
            if agent.place.is_some() {
                ci = rail.ci_link(crate::rail::agent_id(&node.base.id)?)?;
            }
            agent.can_continue_here = match &ci {
                Some(link) => crate::continue_ci::switched_on(rail, &link.dir)?,
                None => false,
            };
        }
        let workstream = node.kind() == NodeKind::Workstream;
        let Some(door) = node.role.door_mut() else {
            return Ok(node);
        };
        let id = &node.base.id;
        let entry = runs.agent(id);
        let slot = entry
            .map(|agent| &agent.slot)
            .filter(|slot| !matches!(slot, Slot::Gone));
        door.final_text = match slot {
            Some(Slot::Running(run)) => {
                run.view()
                    .turn
                    .as_deref()
                    .map(|turn| contracts::agent::FinalText {
                        turn: turn.to_owned(),
                        attempt: run.attempt().to_string(),
                        finished: run.view().finished.to_string(),
                        kind: run.view().final_text,
                    })
            }
            _ => None,
        };
        door.status_revision = match slot {
            Some(Slot::Running(run)) => Some(run.status_revision().clone()),
            // B36: inheriting the ended run's revision closes Messages on the new Attempt.
            Some(Slot::Starting { .. } | Slot::Resuming { .. }) => Some(Ordinal::first()),
            _ => None,
        };
        let live = match slot {
            Some(Slot::Running(run)) if run.relaunching() => Some(run.relaunch_status(finished)),
            Some(Slot::Running(run)) => run.view().status.as_ref().map(|status| {
                shown_status(
                    status,
                    entry.and_then(|agent| agent.facts.wait),
                    entry.and_then(|agent| agent.facts.ask.as_ref()),
                )
            }),
            Some(Slot::Starting { since, .. } | Slot::Resuming { since, .. }) => Some(Status {
                kind: Kind::Working,
                label: "starting".into(),
                since: *since,
                finished: finished.to_string(),
                waiting: None,
            }),
            Some(Slot::ResumeCleanup {
                terminal_id,
                pending,
                ..
            }) => {
                door.terminal_id = Some(terminal_id.clone());
                Some(Status {
                    kind: Kind::Error,
                    label: resume_cleanup_label(*pending).into(),
                    since: self.rail_view.opened,
                    finished: finished.to_string(),
                    waiting: None,
                })
            }
            None | Some(Slot::Closing | Slot::Gone) => None,
        };
        door.status = Some(live.unwrap_or_else(|| Status {
            kind: Kind::Done,
            label: TERMINAL_GONE.into(),
            since: self.rail_view.opened,
            finished: finished.to_string(),
            waiting: None,
        }));
        if let Some(status) = self
            .rail_view
            .statuses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .get(id)
        {
            door.status = Some(status.clone());
            door.status_revision = Some(Ordinal::first());
        } else if let Some(status) = ci.and_then(|link| link.status) {
            door.status = Some(status);
            door.status_revision = Some(Ordinal::first());
        }
        // A22: exited (no live process, and no start in flight), with A21 data to resume.
        let exited = match slot {
            Some(Slot::Running(run)) => run.ended() && !run.relaunching(),
            Some(
                Slot::Starting { .. }
                | Slot::Resuming { .. }
                | Slot::ResumeCleanup { .. }
                | Slot::Closing,
            ) => false,
            None | Some(Slot::Gone) => true,
        };
        door.ended_by = match slot {
            Some(Slot::Running(run)) => run.ended_by(),
            _ => None,
        };
        door.has_conversation = door.can_resume;
        door.feedback_drafts = drafts.get(id).copied().unwrap_or(0);
        door.can_resume &= exited;
        door.yolo = match slot {
            Some(Slot::Running(run)) => run.yolo(),
            Some(
                Slot::Resuming { old: Some(old), .. } | Slot::ResumeCleanup { old: Some(old), .. },
            ) => old.yolo(),
            _ => false,
        };
        if door.can_resume
            && !matches!(slot, Some(Slot::Running(run)) if run.closing())
            && let Some((conversation, cwd)) = rail.conversation(crate::rail::agent_id(id)?)?
        {
            let transcript = entry.and_then(|agent| agent.facts.transcript.as_ref());
            door.overview = transcript
                .filter(|transcript| transcript.conversation == conversation)
                .and_then(|transcript| transcript.read.overview().cloned());
            if transcript.is_none_or(|transcript| transcript.wants_task(&conversation)) {
                self.keep_transcript(id, &conversation, Path::new(&cwd));
            }
        }
        // R3696c: a Workstream holds a channel, inbox, tool call or stray only while a
        // Door runs under its id.
        if workstream && slot.is_none() {
            return Ok(node);
        }
        door.waits = listed_waits(entry, slot);
        door.channel = channel_in(entry);
        door.inbox = self.events.inbox.fact(id);
        if let Some(Facts {
            tool_call, strays, ..
        }) = entry.map(|agent| &agent.facts)
        {
            door.tool_call = tool_call.as_ref().map(|tracked| tracked.call.clone());
            door.stray = strays.clone();
        }
        Ok(node)
    }

    pub(super) fn node(&self, wire: &str) -> Result<RailNode, RpcError> {
        let rail = self.rail();
        let runs = self.runs();
        let finished = finished_of(&rail, wire)?;
        self.present(
            rail.node(crate::rail::agent_id(wire)?)?,
            &runs,
            &rail,
            &rail.feedback_counts()?,
            finished,
        )
    }

    pub(super) fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.view().tree.clone()
    }

    pub(super) fn settled_tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.settle();
        let view = self.view();
        let mut nodes = view.tree.clone()?;
        for node in &mut nodes {
            if let Some(status) = view.before_first_turn.get(&node.base.id)
                && let Some(door) = node.role.door_mut()
            {
                door.status = Some(status.clone());
            }
        }
        Ok(nodes)
    }
}

impl Agents {
    /// Whether this Agent's name has already been chosen explicitly or by its first prompt.
    pub fn naming_settled(&self, wire: &str) -> bool {
        match self.shared.runs().slot(wire) {
            Some(Slot::Running(run)) => run.named(),
            Some(Slot::Starting { named, .. }) => *named,
            _ => true,
        }
    }

    /// U6380c: whether the user named the wire id `wire`; a row that is gone reads false.
    pub fn user_named(&self, wire: &str) -> bool {
        crate::rail::agent_id(wire)
            .and_then(|id| self.shared.rail().user_named(id))
            .unwrap_or(false)
    }

    /// A8645g: the pin kept for Agent `wire`, `None` when it has none.
    pub fn pin(&self, wire: &str) -> Result<Option<contracts::agent::Pin>, RpcError> {
        Ok(self.shared.rail().pin(crate::rail::agent_id(wire)?)?)
    }

    /// A8646a: the latest verdict on each pin fact of Agent `wire`, `None` until a check.
    pub fn pin_checks(
        &self,
        wire: &str,
    ) -> Result<Option<Vec<contracts::agent::PinCheck>>, RpcError> {
        Ok(self
            .shared
            .rail()
            .pin_checks(crate::rail::agent_id(wire)?)?)
    }

    /// RS8854: the cause Agent `wire`'s current Attempt ended with, kept across a Daemon restart.
    pub fn run_end(&self, wire: &str) -> Result<Option<contracts::agent::RunEnd>, RpcError> {
        Ok(self.shared.rail().run_end(crate::rail::agent_id(wire)?)?)
    }

    /// TS16: the Agents whose first prompt has no receipt yet, so an `idle` they show is the
    /// start-up prompt, not the end of a turn.
    pub fn owing_first_turn(&self) -> Result<std::collections::HashSet<String>, RpcError> {
        Ok(self
            .shared
            .rail()
            .owing_first_instructions()?
            .into_iter()
            .collect())
    }

    /// Resolve an Agent's current Rail name for prose, preserving storage failures.
    pub fn rail_name(&self, wire: &str) -> Result<String, RpcError> {
        Ok(self.shared.rail().name_or_gone(wire)?)
    }

    pub fn former_holder(&self, name: &str) -> Option<RailNode> {
        self.shared.rail().former_holder(name)
    }

    /// Preserve canonical Rail identities after their nodes leave the live tree.
    pub fn rail_last_id(&self) -> Result<i64, RpcError> {
        Ok(self.shared.rail().last_id()?)
    }

    /// H21: the Agent a call from process `pid` is by, found by walking its parents to the
    /// `claude` of a running Agent; `None` for a process that descends from no Agent.
    pub fn agent_of_peer(&self, pid: u32) -> Option<String> {
        let claudes: HashMap<u32, String> = self
            .running_programs()
            .into_iter()
            .map(|(id, pid)| (pid, id))
            .collect();
        peer::agent_above(pid, &claudes, peer::parent_of)
    }

    /// D8: each running Agent with the pid of its program; an Agent that is not running has none.
    pub fn running_programs(&self) -> Vec<(String, u32)> {
        self.shared.view().programs.clone()
    }

    pub fn guardable_programs(&self) -> Vec<(String, u32)> {
        let waiting: std::collections::HashSet<String> = self
            .shared
            .runs()
            .iter()
            .filter_map(|(id, agent)| match &agent.slot {
                Slot::Running(run) => (run.view().status.as_ref().map(|s| s.kind)
                    == Some(contracts::Kind::NeedsYou))
                .then(|| id.to_string()),
                _ => None,
            })
            .collect();
        self.running_programs()
            .into_iter()
            .filter(|(id, _)| !waiting.contains(id))
            .collect()
    }

    /// AMG10: each Agent whose run is starting, resuming or running with no stop begun. A failed
    /// resume still holds its Terminal, so it counts.
    pub fn live_agents(&self) -> std::collections::HashSet<String> {
        self.shared
            .runs()
            .iter()
            .filter(|(_, agent)| match &agent.slot {
                Slot::Running(run) => !run.closing() && !run.ended(),
                Slot::Closing | Slot::Gone => false,
                Slot::Starting { .. } | Slot::Resuming { .. } | Slot::ResumeCleanup { .. } => true,
            })
            .map(|(id, _)| id.to_string())
            .collect()
    }

    /// A8473e: the memory guard is about to kill Agent `id`'s program; its run end names the guard.
    pub fn note_guard_end(&self, id: &str) {
        let Some(id) = AgentId::parse(id) else {
            return;
        };
        if let Some(Agent {
            slot: Slot::Running(run),
            ..
        }) = self.shared.runs().get_mut(&id)
        {
            run.note_end(contracts::agent::EndedBy::Guard, None);
        }
    }

    /// A33: `waits` maps each Agent to the lowest open blocker of its blocked Todos.
    pub fn set_waits(&self, waits: HashMap<String, u32>) {
        self.shared.set_waits(waits);
    }

    pub fn set_listed_waits(&self, next: HashMap<String, Vec<contracts::agent::Wait>>) {
        self.shared.set_listed_waits(next);
    }

    pub fn set_ask_hold(&self, wire: &str, hold: Option<crate::ask_holder::Hold>) {
        self.shared.set_ask_hold(wire, hold);
    }

    /// RC8901h: update one Agent's open blocker without touching unrelated Agents.
    pub fn set_wait(&self, wire: &str, wait: Option<u32>) {
        self.shared.set_wait(wire, wait);
    }

    /// A8646a, A8646b: record a parent's verdicts on the pin facts of its child's report and
    /// return the notes the `drifted` ones owe the child, in fact order. A refusal records nothing.
    pub fn check_report(
        &self,
        ctx: &Ctx,
        params: contracts::agent::CheckReportParams,
    ) -> Result<Vec<String>, RpcError> {
        use contracts::agent::PinCheckKind;
        let contracts::agent::CheckReportParams {
            agent,
            mut verdicts,
        } = params;
        let id = crate::rail::agent_id(&agent)?;
        let node = self.shared.rail().node(id)?;
        if ctx.actor.kind != ActorKind::Agent
            || node.parent.as_deref() != Some(ctx.actor.id.as_str())
        {
            return Err(RpcError::forbidden(format!(
                "only the Agent that spawned {} checks its report",
                node.name
            )));
        }
        let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
        let pin = self
            .shared
            .rail()
            .pin(id)?
            .ok_or_else(|| invalid(format!("{} has no pin", node.name)))?;
        if let Some(message) = crate::pin_range::refusal(&node.name, pin.facts.len(), &verdicts) {
            return Err(invalid(message));
        }
        let mut named = std::collections::HashSet::new();
        for verdict in &verdicts {
            if !named.insert(verdict.fact) {
                return Err(invalid(format!(
                    "pin fact {} is named more than once",
                    verdict.fact
                )));
            }
            if verdict.kind != PinCheckKind::Held
                && verdict
                    .note
                    .as_deref()
                    .is_none_or(|note| note.trim().is_empty())
            {
                return Err(invalid(format!(
                    "a verdict on pin fact {} that is not held needs a note",
                    verdict.fact
                )));
            }
            if verdict
                .note
                .as_deref()
                .is_some_and(|note| note.len() > MAX_PIN_NOTE_BYTES)
            {
                return Err(invalid(format!(
                    "the note on pin fact {} is over {MAX_PIN_NOTE_BYTES} bytes",
                    verdict.fact
                )));
            }
            if verdict
                .note
                .as_deref()
                .is_some_and(|note| note.lines().count() > 2)
            {
                return Err(invalid(format!(
                    "the note on pin fact {} is over two lines",
                    verdict.fact
                )));
            }
        }
        verdicts.sort_by_key(|verdict| verdict.fact);
        self.shared.rail().record_pin_checks(id, &verdicts)?;
        ctx.touch(contracts::Verb::Wrote, &format!("agent:{agent}"))?;
        ctx.emit(EventData::RailChanged);
        Ok(verdicts
            .iter()
            .filter(|verdict| verdict.kind == PinCheckKind::Drifted)
            .filter_map(|verdict| {
                let fact = pin.facts.get(verdict.fact as usize - 1)?;
                let head = format!("Your report breaks pin fact {}: “", verdict.fact);
                let tail = format!(
                    "”\n{}\nFix that, then report again.",
                    verdict.note.as_deref().unwrap_or_default().trim()
                );
                let room = MAX_MESSAGE_BODY_BYTES.saturating_sub(head.len() + tail.len());
                let quote = if fact.len() <= room {
                    fact.clone()
                } else {
                    let mut end = room.saturating_sub('…'.len_utf8());
                    while !fact.is_char_boundary(end) {
                        end -= 1;
                    }
                    format!("{}…", &fact[..end])
                };
                Some(format!("{head}{quote}{tail}"))
            })
            .collect())
    }

    /// O4, O13: replace the order of an Agent or a Door, and Steer it the new one unless the caller is
    /// the Agent itself. A child change by an Agent waits for
    /// the physical Steer and submit. Post-storage errors name the stored Order:
    /// A refused Steer reports no bytes; UNKNOWN_OUTCOME forbids blind retry.
    /// Direct user changes retain O4's asynchronous Steer.
    pub(super) async fn set_order(
        &self,
        ctx: &Ctx,
        params: SetOrderParams,
    ) -> Result<RailNode, RpcError> {
        let SetOrderParams {
            id,
            order,
            captured,
        } = params;
        let order = valid_explicit_order(order)?;
        self.shared.rail().node(crate::rail::agent_id(&id)?)?;
        let allowed = match ctx.actor.kind {
            ActorKind::User => true,
            // O13: a Door sets the order only of an Agent it, or an Agent under it, spawned.
            ActorKind::Agent => {
                ctx.actor.id == id
                    || match crate::rail::agent_id(&ctx.actor.id) {
                        Ok(door) => self
                            .shared
                            .rail()
                            .spawned_under(crate::rail::agent_id(&id)?, door)?,
                        Err(_) => false,
                    }
            }
            ActorKind::Ext | ActorKind::Guest => false,
        };
        if !allowed {
            return Err(RpcError::forbidden(format!(
                "{} may not set the order of {}",
                if ctx.actor.kind == ActorKind::Agent {
                    self.rail_name(&ctx.actor.id)?
                } else {
                    ctx.actor.id.clone()
                },
                self.rail_name(&id)?
            )));
        }
        let node =
            self.shared
                .rail()
                .set_order(crate::rail::agent_id(&id)?, &order, captured.as_ref())?;
        ctx.touch(contracts::Verb::Wrote, &format!("agent:{id}"))?;
        ctx.emit(EventData::RailChanged);
        if let Some(attempt) = node.attempt() {
            let title = match &order {
                Order::Work { title, .. } => title.clone(),
                Order::Clarification { .. } => None,
            };
            let _ = self.shared.observe(
                Actor::daemon(),
                &id,
                attempt.as_str(),
                crate::Observation::Order(title),
            );
        }
        if ctx.actor.id != id {
            // A4452d: a changed Order reaches the target's inbox, never its Terminal.
            let shared = Arc::clone(&self.shared);
            let mut text = order::steer(&order, None);
            let mut delivery = None;
            if let Some(attempt) = node.attempt() {
                let mut rail = shared.rail();
                let agent = crate::rail::agent_id(&id)?;
                if let Some(revision) = rail.order_revision(agent)? {
                    let (prepared, kept) =
                        rail.prepare_hinted(agent, &revision, attempt.as_str(), &text, false)?;
                    delivery = Some(prepared);
                    text = kept;
                }
            }
            // User orders use the same physical-delivery admission as user Messages:
            // retained automatic notes can follow this instruction, never precede it.
            let from = if ctx.actor.kind == ActorKind::User {
                ctx.actor.clone()
            } else {
                Actor::daemon()
            };
            let sent = shared.coordinate(from, &id, None, text).await;
            if let (Ok(_), Some(delivery)) = (&sent, &delivery) {
                shared
                    .rail()
                    .instruction_state(delivery, contracts::agent::InstructionState::Submitted)?;
            }
            if let Err(err) = sent {
                if ctx.actor.kind == ActorKind::Agent {
                    let mut error = RpcError::from(PromptError::from(err));
                    error.message = format!("Order stored; not sent: {}", error.message);
                    return Err(error);
                }
                log::warn!("agents: the new order of {id} was not sent: {err}");
            }
        }
        self.shared.node(&node.id)
    }
}

#[cfg(test)]
mod tests;

mod order_checks;
mod published;
pub(crate) use order_checks::{
    cut_title, valid_explicit_order, valid_order, visibility_protection, visibility_reason,
};
