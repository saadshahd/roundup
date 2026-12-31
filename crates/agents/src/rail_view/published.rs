use std::sync::atomic::Ordering;
use std::sync::{PoisonError, TryLockError};

use super::*;

pub(crate) struct RailView {
    pub(super) programs: Vec<(String, u32)>,
    pub(super) tree: Result<Vec<RailNode>, RpcError>,
    pub(super) revision: Option<u64>,
    pub(super) undelivered: HashMap<String, String>,
    pub(crate) undelivered_epoch: u64,
    pub(super) before_first_turn: HashMap<String, Status>,
}

impl Default for RailView {
    fn default() -> Self {
        Self {
            programs: Vec::new(),
            tree: Ok(Vec::new()),
            revision: None,
            undelivered: HashMap::new(),
            undelivered_epoch: 0,
            before_first_turn: HashMap::new(),
        }
    }
}

fn take_without_waiting<T>(mutex: &Mutex<T>) -> Option<MutexGuard<'_, T>> {
    match mutex.try_lock() {
        Ok(guard) => Some(guard),
        Err(TryLockError::Poisoned(err)) => Some(err.into_inner()),
        Err(TryLockError::WouldBlock) => None,
    }
}

fn is_locked<T>(mutex: &Mutex<T>) -> bool {
    take_without_waiting(mutex).is_none()
}

pub(super) struct TranscriptSnapshot {
    pub(super) conversation: String,
    pub(super) overview: Option<contracts::agent::ConversationOverview>,
    pub(super) wants_read: bool,
}

pub(super) struct RunningSnapshot {
    pub(super) attempt: String,
    pub(super) status_revision: Ordinal,
    pub(super) status: Option<Status>,
    pub(super) turn: Option<String>,
    pub(super) finished: u64,
    pub(super) final_text: contracts::agent::FinalTextKind,
    pub(super) relaunching: bool,
    pub(super) ended: bool,
    pub(super) closing: bool,
    pub(super) yolo: bool,
    pub(super) cwd: String,
    pub(super) awaiting_first_turn: bool,
}

impl RunningSnapshot {
    fn from_run(run: &crate::Run) -> Self {
        let view = run.view();
        Self {
            attempt: run.attempt().to_owned(),
            status_revision: run.status_revision().clone(),
            status: view.status.clone(),
            turn: view.turn.as_deref().map(str::to_owned),
            finished: view.finished,
            final_text: view.final_text,
            relaunching: run.relaunching(),
            ended: run.ended(),
            closing: run.closing(),
            yolo: run.yolo(),
            cwd: run.cwd().to_owned(),
            awaiting_first_turn: run.awaiting_first_turn(),
        }
    }
}

pub(super) enum SlotSnapshot {
    Starting {
        since: i64,
    },
    Resuming {
        since: i64,
        old_yolo: bool,
    },
    Running(RunningSnapshot),
    ResumeCleanup {
        terminal_id: String,
        pending: bool,
        old_yolo: bool,
    },
    Closing,
    Gone,
}

pub(crate) struct RunSnapshot {
    pub(super) slot: SlotSnapshot,
    pub(super) held_end: Option<Option<contracts::agent::EndedBy>>,
    pub(super) kept_terminal: Option<String>,
    pub(super) wait: Option<u32>,
    pub(super) ask: Option<crate::ask_holder::Hold>,
    pub(super) waits: Vec<contracts::agent::Wait>,
    pub(super) channel: Option<contracts::agent::Channel>,
    pub(super) tool_call: Option<contracts::agent::ToolCall>,
    pub(super) strays: Vec<contracts::agent::Stray>,
    pub(super) transcript: Option<TranscriptSnapshot>,
}

impl RunSnapshot {
    /// The one run `present` needs for the node `wire` names.
    pub(crate) fn only(wire: &str, runs: &HashMap<AgentId, Agent>) -> HashMap<AgentId, Self> {
        AgentId::parse(wire)
            .and_then(|id| Some((id, Self::from_agent(runs.get(&id)?))))
            .into_iter()
            .collect()
    }

    fn from_agent(agent: &Agent) -> Self {
        let slot = match &agent.slot {
            Slot::Starting { since, .. } => SlotSnapshot::Starting { since: *since },
            Slot::Resuming { since, old, .. } => SlotSnapshot::Resuming {
                since: *since,
                old_yolo: old.as_ref().is_some_and(|run| run.yolo()),
            },
            Slot::Running(run) => SlotSnapshot::Running(RunningSnapshot::from_run(run)),
            Slot::ResumeCleanup {
                terminal_id,
                pending,
                old,
                ..
            } => SlotSnapshot::ResumeCleanup {
                terminal_id: terminal_id.clone(),
                pending: *pending,
                old_yolo: old.as_ref().is_some_and(|run| run.yolo()),
            },
            Slot::Closing => SlotSnapshot::Closing,
            Slot::Gone => SlotSnapshot::Gone,
        };
        let transcript = agent
            .facts
            .transcript
            .as_ref()
            .map(|transcript| TranscriptSnapshot {
                conversation: transcript.conversation.clone(),
                overview: transcript.read.overview().cloned(),
                wants_read: transcript.wants_task(&transcript.conversation),
            });
        Self {
            slot,
            held_end: agent.slot.held_end(),
            kept_terminal: agent.slot.kept_terminal(),
            wait: agent.facts.wait,
            ask: agent.facts.ask.clone(),
            waits: crate::waits::listed(Some(agent), Some(&agent.slot)),
            channel: channel_in(Some(agent)),
            tool_call: agent
                .facts
                .tool_call
                .as_ref()
                .map(|tracked| tracked.call.clone()),
            strays: agent.facts.strays.clone(),
            transcript,
        }
    }
}

/// What a view takes from `runs` and the Terminals, copied while `runs` was held so that they agree.
pub(super) struct Snapshot {
    runs: HashMap<AgentId, RunSnapshot>,
    programs: Vec<(String, u32)>,
    program_pids: Vec<u32>,
}

impl Shared {
    pub(super) fn snapshot(&self, runs: &HashMap<AgentId, Agent>) -> Snapshot {
        let programs = runs
            .iter()
            .filter_map(|(id, agent)| match &agent.slot {
                Slot::Running(run) => self
                    .terminals
                    .program_pid(run.terminal_id())
                    .map(|pid| (id.to_string(), pid)),
                _ => None,
            })
            .collect();
        Snapshot {
            runs: runs
                .iter()
                .map(|(&id, agent)| (id, RunSnapshot::from_agent(agent)))
                .collect(),
            programs,
            program_pids: self.terminals.program_pids(),
        }
    }

    pub(super) fn build_view(
        &self,
        rail: &rail::Rail,
        rail_revision: Option<u64>,
        moved: u64,
        snapshot: &Snapshot,
        before: Option<&RailView>,
    ) -> RailView {
        #[cfg(test)]
        {
            let hold = self
                .rail_view
                .build_hold
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .take();
            if let Some(hold) = hold {
                hold();
            }
        }
        let runs = &snapshot.runs;
        let tree = (|| -> Result<Vec<RailNode>, RpcError> {
            let drafts = rail.feedback_counts()?;
            Ok(rail.tree_with(|node, finished| self.present(node, runs, rail, &drafts, finished))?)
        })();
        let undelivered: HashMap<String, String> = rail
            .undelivered_prompts()
            .map(|rows| rows.into_iter().collect())
            .unwrap_or_default();
        let (kept, epoch) = before.map_or((None, 0), |view| {
            (Some(&view.undelivered), view.undelivered_epoch)
        });
        let undelivered_epoch = epoch + u64::from(kept != Some(&undelivered));
        let programs = snapshot.programs.clone();
        let known: Vec<String> = runs.keys().map(ToString::to_string).collect();
        crate::peer::remember_terminals(&programs, &snapshot.program_pids, &known);
        let before_first_turn = tree
            .iter()
            .flatten()
            .filter_map(|node| {
                let key = AgentId::parse(&node.base.id)?;
                let SlotSnapshot::Running(run) = &runs.get(&key)?.slot else {
                    return None;
                };
                let status = node.status()?;
                let shown =
                    crate::agent::first_turn_status(status.clone(), run.awaiting_first_turn);
                (shown != *status).then(|| (node.base.id.clone(), shown))
            })
            .collect();
        RailView {
            programs,
            tree,
            revision: rail_revision.map(|stored| stored + moved),
            undelivered,
            undelivered_epoch,
            before_first_turn,
        }
    }

    pub(crate) fn publish_if_pending(&self) {
        let state = &self.rail_view;
        while state.behind() {
            let Some(gate) = take_without_waiting(&state.publishing) else {
                return;
            };
            let rail = take_without_waiting(&self.rail);
            let runs = take_without_waiting(&self.runs);
            if let (Some(rail), Some(runs)) = (rail, runs) {
                self.store_view(rail, runs);
                continue;
            }
            drop(gate);
            if is_locked(&self.rail) || is_locked(&self.runs) {
                return;
            }
        }
    }

    pub(crate) fn announce(&self, actor: Actor, event: EventData) {
        self.rail_view.queue(actor, event);
        self.publish_if_pending();
    }

    pub(crate) fn hold_rail_changes(&self) {
        let me = self.me.clone();
        self.bus.hold_rail_changed(move |actor| {
            let shared = me.upgrade();
            if let Some(shared) = &shared {
                shared.announce(actor.clone(), EventData::RailChanged);
            }
            shared.is_some()
        });
    }

    pub(crate) fn settle(&self) {
        if self.rail_view.behind() {
            self.publish(|state| state.behind());
        }
    }

    fn publish(&self, needed: impl FnOnce(&State) -> bool) {
        let state = &self.rail_view;
        let gate = state
            .publishing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if needed(state) {
            let rail = state.locks.take_rail(&self.rail);
            let runs = state.locks.take_runs(&self.runs);
            self.store_view(rail, runs);
        }
        drop(gate);
        self.publish_if_pending();
    }

    /// Holds `rail` and `runs` only long enough to copy them; the view is built with both free.
    fn store_view(
        &self,
        rail: MutexGuard<'_, rail::Rail>,
        runs: MutexGuard<'_, HashMap<AgentId, Agent>>,
    ) {
        let state = &self.rail_view;
        let mut returned = false;
        for id in state
            .wakes
            .take()
            .iter()
            .filter_map(|id| crate::rail::agent_id(id).ok())
        {
            match rail.unsettle_with_ancestors(id) {
                Ok(changed) => returned |= changed,
                Err(error) => log::warn!("agents: could not bring back a settled row: {error}"),
            }
        }
        let moved = state.moved.load(Ordering::SeqCst);
        let snapshot = self.snapshot(&runs);
        // Only the holder of `publishing` takes the reader, so this never waits.
        let mut reader = state
            .rail_reader
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        reader.follow(&rail);
        // Taken while `rail` still keeps writers out, so the snapshot matches `revision`.
        // The reader cannot read it: a revision counts its own connection's writes.
        let read = reader
            .begin_read()
            .inspect_err(|error| log::warn!("agents: the view reads without a snapshot: {error}"));
        let revision = rail.revision().ok();
        drop((runs, rail));
        let before = state.view.load_full();
        let view = self.build_view(&reader, revision, moved, &snapshot, before.as_deref());
        drop(read);
        state.view.store(Some(Arc::new(view)));
        state.published.store(moved, Ordering::SeqCst);
        state.send_queued(&self.bus, moved);
        if returned {
            self.bus.send_now(Actor::daemon(), EventData::RailChanged);
        }
    }

    pub(crate) fn refreshed_tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.publish(|_| true);
        self.view().tree.clone()
    }

    pub(crate) fn view(&self) -> Arc<RailView> {
        if let Some(view) = self.rail_view.view.load_full() {
            return view;
        }
        self.publish(|_| true);
        self.rail_view.view.load_full().unwrap_or_default()
    }
}

impl crate::Agents {
    pub fn hold_rail_changes(&self) {
        self.shared.hold_rail_changes();
    }
}
