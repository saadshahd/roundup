use super::*;

pub(crate) type Job = Box<dyn FnOnce(&Shared) -> Result<(), RpcError> + Send>;

/// What `apply_with` leaves for after the `rail` and `runs` guards drop: one batch per Signal, in
/// the order the guards admitted them, each run in its own order and stopped at its first failure.
#[derive(Default)]
pub(crate) struct Later {
    queue: Mutex<std::collections::VecDeque<Vec<Job>>>,
    turn: Mutex<()>,
    /// Owner records are read, changed and replaced whole, so two writers never interleave.
    pub(crate) owners: Mutex<()>,
    #[cfg(test)]
    pub(crate) owner_write: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// Runs the queued effects when the guards its holder declared after it are gone.
pub(crate) struct AfterGuards<'a>(pub(crate) &'a Shared);

impl Drop for AfterGuards<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.0.run_later();
        }
    }
}

impl Later {
    pub(crate) fn push(&self, batch: Vec<Job>) {
        if !batch.is_empty() {
            let mut queue = self.queue.lock().unwrap_or_else(|e| e.into_inner());
            queue.push_back(batch);
        }
    }
}

impl Shared {
    pub(crate) fn run_later(&self) {
        let later = &self.events.later;
        let _turn = later.turn.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let batch = later
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop_front();
            let Some(batch) = batch else {
                return;
            };
            for job in batch {
                if let Err(err) = job(self) {
                    log::warn!("agents: an effect left after the guards failed: {err}");
                    break;
                }
            }
        }
    }
}
