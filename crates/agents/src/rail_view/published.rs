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
        for _ in 0..3 {
            if !state.behind() {
                return;
            }
            let Some(_gate) = take_without_waiting(&state.publishing) else {
                return;
            };
            let Some(rail) = take_without_waiting(&self.rail) else {
                return;
            };
            let Some(runs) = take_without_waiting(&self.runs) else {
                return;
            };
            self.store_view(rail, runs);
        }
    }

    pub(crate) fn settle(&self) {
        if self.rail_view.behind() {
            self.publish(|state| state.behind());
        }
    }

    fn publish(&self, needed: impl FnOnce(&State) -> bool) {
        let state = &self.rail_view;
        let _gate = state
            .publishing
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        if needed(state) {
            let rail = state.locks.take_rail(&self.rail);
            let runs = state.locks.take_runs(&self.runs);
            self.store_view(rail, runs);
        }
    }

    fn store_view(
        &self,
        rail: MutexGuard<'_, rail::Rail>,
        runs: MutexGuard<'_, HashMap<AgentId, Agent>>,
    ) {
        let state = &self.rail_view;
        let moved = state.moved.load(Ordering::SeqCst);
        let before = state.view.load_full();
        let view = self.build_view(&rail, &runs, before.as_deref());
        drop((runs, rail));
        state.view.store(Some(Arc::new(view)));
        state.published.store(moved, Ordering::SeqCst);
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
