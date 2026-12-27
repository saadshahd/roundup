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

impl Shared {
    pub(super) fn build_view(
        &self,
        rail: &rail::Rail,
        runs: &HashMap<AgentId, Agent>,
        before: Option<&RailView>,
    ) -> RailView {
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
        let programs: Vec<(String, u32)> = runs
            .iter()
            .filter_map(|(id, agent)| match &agent.slot {
                Slot::Running(run) => self
                    .terminals
                    .program_pid(run.terminal_id())
                    .map(|pid| (id.to_string(), pid)),
                _ => None,
            })
            .collect();
        let known: Vec<String> = runs.keys().map(ToString::to_string).collect();
        crate::peer::remember_terminals(&programs, &self.terminals.program_pids(), &known);
        let before_first_turn = tree
            .iter()
            .flatten()
            .filter_map(|node| {
                let Slot::Running(run) = runs.slot(&node.base.id)? else {
                    return None;
                };
                let status = node.status()?;
                let shown = run.until_first_turn(status.clone());
                (shown != *status).then(|| (node.base.id.clone(), shown))
            })
            .collect();
        RailView {
            programs,
            tree,
            revision: rail
                .revision()
                .ok()
                .map(|stored| stored + self.rail_view.moved.load(Ordering::SeqCst)),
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

    fn store_view(
        &self,
        rail: MutexGuard<'_, rail::Rail>,
        runs: MutexGuard<'_, HashMap<AgentId, Agent>>,
    ) {
        let state = &self.rail_view;
        let moved = state.moved.load(Ordering::SeqCst);
        let before = state.view.load_full();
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
        let view = self.build_view(&rail, &runs, before.as_deref());
        state.view.store(Some(Arc::new(view)));
        drop((runs, rail));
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
