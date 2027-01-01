use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};

use tokio::sync::{OnceCell, Semaphore};

pub const GIT_READS: usize = 4;
pub const GIT_WAIT: std::time::Duration = std::time::Duration::from_secs(10);
pub const FOLDS: usize = 3;
pub const DELETES: usize = 1;
pub const PINGS: usize = 1;
pub const UNLANED: usize = 503;
pub const BLOCKING_THREADS: usize = GIT_READS + FOLDS + DELETES + PINGS + UNLANED;

pub struct Lane(pub(crate) Arc<Semaphore>);

impl Lane {
    pub fn new(permits: usize) -> Self {
        Self(Arc::new(Semaphore::new(permits)))
    }

    pub async fn joined<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, tokio::task::JoinError> {
        let permit = Arc::clone(&self.0).acquire_owned().await;
        Self::run(permit, work).await
    }

    pub async fn joined_within<T: Send + 'static>(
        &self,
        wait: std::time::Duration,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Option<Result<T, tokio::task::JoinError>> {
        let permit = tokio::time::timeout(wait, Arc::clone(&self.0).acquire_owned())
            .await
            .ok()?;
        Some(Self::run(permit, work).await)
    }

    #[expect(
        clippy::disallowed_methods,
        reason = "the lane module owns the raw spawns"
    )]
    async fn run<T: Send + 'static>(
        permit: Result<tokio::sync::OwnedSemaphorePermit, tokio::sync::AcquireError>,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, tokio::task::JoinError> {
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
    }

    pub(crate) async fn blocking_within<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, crate::worktree::WorktreeError> {
        match self.joined_within(GIT_WAIT, work).await {
            Some(Ok(done)) => Ok(done),
            Some(Err(err)) => std::panic::resume_unwind(err.into_panic()),
            None => Err(crate::worktree::WorktreeError::Failed(
                "the git lane was busy; retry".into(),
            )),
        }
    }

    pub async fn blocking<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> T {
        match self.joined(work).await {
            Ok(done) => done,
            Err(err) => std::panic::resume_unwind(err.into_panic()),
        }
    }
}

pub fn thread<T: Send + 'static>(
    name: &str,
    work: impl FnOnce() -> T + Send + 'static,
) -> Option<std::thread::JoinHandle<T>> {
    std::thread::Builder::new()
        .name(name.into())
        .spawn(work)
        .inspect_err(|err| log::warn!("agents: could not start the {name} thread: {err}"))
        .ok()
}

struct Reads<V> {
    running: Option<Arc<OnceCell<V>>>,
    queued: Option<Arc<OnceCell<V>>>,
    gate: Arc<tokio::sync::Mutex<()>>,
}

type Entries<V> = Arc<Mutex<HashMap<String, Reads<V>>>>;

pub struct Join<V: Clone> {
    entries: Entries<V>,
}

impl<V: Clone> Default for Join<V> {
    fn default() -> Self {
        Self {
            entries: Arc::default(),
        }
    }
}

struct Leave<V> {
    entries: Entries<V>,
    key: String,
    cell: Arc<OnceCell<V>>,
}

impl<V> Drop for Leave<V> {
    fn drop(&mut self) {
        let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(reads) = entries.get_mut(&self.key) {
            if reads
                .running
                .as_ref()
                .is_some_and(|cell| Arc::ptr_eq(cell, &self.cell))
            {
                reads.running = None;
            }
            if reads.running.is_none() && reads.queued.is_none() {
                entries.remove(&self.key);
            }
        }
    }
}

impl<V: Clone> Join<V> {
    pub async fn run(&self, key: &str, work: impl Future<Output = V>) -> V {
        let (cell, gate) = {
            let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
            let reads = entries.entry(key.to_owned()).or_insert_with(|| Reads {
                running: None,
                queued: None,
                gate: Arc::default(),
            });
            let cell = match (&reads.queued, &reads.running) {
                (Some(queued), _) => Arc::clone(queued),
                (None, Some(_)) => Arc::clone(reads.queued.insert(Arc::default())),
                (None, None) => Arc::clone(reads.running.insert(Arc::default())),
            };
            (cell, Arc::clone(&reads.gate))
        };
        cell.get_or_init(|| async {
            let _turn = gate.lock().await;
            {
                let mut entries = self.entries.lock().unwrap_or_else(|e| e.into_inner());
                if let Some(reads) = entries.get_mut(key)
                    && reads
                        .queued
                        .as_ref()
                        .is_some_and(|queued| Arc::ptr_eq(queued, &cell))
                {
                    reads.queued = None;
                    reads.running = Some(Arc::clone(&cell));
                }
            }
            let _leave = Leave {
                entries: Arc::clone(&self.entries),
                key: key.to_owned(),
                cell: Arc::clone(&cell),
            };
            work.await
        })
        .await
        .clone()
    }
}

#[derive(Default)]
pub struct Ordered {
    gates: Mutex<HashMap<String, Arc<tokio::sync::Mutex<()>>>>,
}

impl Ordered {
    pub async fn run<T>(&self, key: &str, work: impl Future<Output = T>) -> T {
        let gate = {
            let mut gates = self.gates.lock().unwrap_or_else(|e| e.into_inner());
            Arc::clone(gates.entry(key.to_owned()).or_default())
        };
        let turn = gate.lock().await;
        let done = work.await;
        drop(turn);
        let mut gates = self.gates.lock().unwrap_or_else(|e| e.into_inner());
        if Arc::strong_count(&gate) == 2 {
            gates.remove(key);
        }
        done
    }
}

pub struct Deletes {
    queue: Sender<PathBuf>,
}

impl Deletes {
    pub fn start(delete: impl Fn(&std::path::Path) -> io::Result<()> + Send + 'static) -> Self {
        let (queue, deletes) = channel::<PathBuf>();
        let spawned = std::thread::Builder::new()
            .name("worktree-delete".into())
            .spawn(move || {
                #[cfg(target_vendor = "apple")]
                if let Err(err) = native::run_in_background() {
                    log::warn!("agents: folder deletes run at normal priority: {err}");
                }
                for aside in deletes {
                    if let Err(err) = delete(&aside) {
                        log::warn!("agents: could not delete {}: {err}", aside.display());
                    }
                }
            });
        if let Err(err) = spawned {
            log::warn!("agents: could not start the folder deletes: {err}");
        }
        Self { queue }
    }

    pub fn submit(&self, aside: PathBuf) {
        if let Err(err) = self.queue.send(aside) {
            log::warn!("agents: could not queue a folder delete: {err}");
        }
    }
}

pub fn deletes() -> &'static Deletes {
    static DELETE_LANE: LazyLock<Deletes> =
        LazyLock::new(|| Deletes::start(|aside| std::fs::remove_dir_all(aside)));
    &DELETE_LANE
}

pub fn unlaned() -> &'static Lane {
    static UNLANED_LANE: LazyLock<Lane> = LazyLock::new(|| Lane::new(UNLANED));
    &UNLANED_LANE
}

pub fn git() -> &'static Lane {
    static GIT_LANE: LazyLock<Lane> = LazyLock::new(|| Lane::new(GIT_READS));
    &GIT_LANE
}

#[cfg(test)]
#[path = "lane_tests.rs"]
mod tests;
