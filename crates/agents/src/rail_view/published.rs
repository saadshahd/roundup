use std::sync::atomic::Ordering;
use std::sync::{PoisonError, TryLockError};

use super::*;

pub(crate) struct RailView {
    pub(super) programs: Vec<(String, u32)>,
    pub(super) tree: Result<Vec<RailNode>, RpcError>,
    pub(super) revision: Option<u64>,
    pub(super) undelivered: HashMap<String, String>,
    pub(crate) undelivered_epoch: u64,
}

impl Default for RailView {
    fn default() -> Self {
        Self {
            programs: Vec::new(),
            tree: Ok(Vec::new()),
            revision: None,
            undelivered: HashMap::new(),
            undelivered_epoch: 0,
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
        RailView {
            programs,
            tree,
            revision: rail
                .revision()
                .ok()
                .map(|stored| stored + self.rail_view.moved.load(Ordering::SeqCst)),
            undelivered,
            undelivered_epoch,
        }
    }

    pub(super) fn publish_if_pending(&self) {
        if self.rail_view.pending.load(Ordering::SeqCst) {
            self.publish(false);
        }
    }

    pub(crate) fn settle(&self) {
        if self.rail_view.pending.load(Ordering::SeqCst) {
            self.publish(true);
        }
    }

    pub(super) fn publish(&self, wait: bool) {
        let state = &self.rail_view;
        for _ in 0..3 {
            let gate = if wait {
                Some(
                    state
                        .publishing
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner),
                )
            } else {
                take_without_waiting(&state.publishing)
            };
            let Some(_gate) = gate else {
                return;
            };
            state.pending.store(false, Ordering::SeqCst);
            let taken = if wait {
                Some((
                    state.locks.take_rail(&self.rail),
                    state.locks.take_runs(&self.runs),
                ))
            } else {
                take_without_waiting(&self.rail)
                    .and_then(|rail| Some((rail, take_without_waiting(&self.runs)?)))
            };
            let Some((rail, runs)) = taken else {
                state.pending.store(true, Ordering::SeqCst);
                return;
            };
            let before = state.view.load_full();
            let view = self.build_view(&rail, &runs, before.as_deref());
            drop((runs, rail));
            state.view.store(Some(Arc::new(view)));
            if !state.pending.load(Ordering::SeqCst) {
                return;
            }
        }
    }

    pub(crate) fn refreshed_tree(&self) -> Result<Vec<RailNode>, RpcError> {
        self.rail_view.pending.store(true, Ordering::SeqCst);
        self.publish(true);
        self.view().tree.clone()
    }

    pub(crate) fn view(&self) -> Arc<RailView> {
        if let Some(view) = self.rail_view.view.load_full() {
            return view;
        }
        self.publish(true);
        self.rail_view.view.load_full().unwrap_or_default()
    }
}
