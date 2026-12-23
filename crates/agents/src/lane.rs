use std::collections::HashMap;
use std::future::Future;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, LazyLock, Mutex};

use tokio::sync::{OnceCell, Semaphore};

pub const GIT_READS: usize = 4;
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

    #[expect(
        clippy::disallowed_methods,
        reason = "the lane module owns the raw spawns"
    )]
    pub async fn joined<T: Send + 'static>(
        &self,
        work: impl FnOnce() -> T + Send + 'static,
    ) -> Result<T, tokio::task::JoinError> {
        let permit = Arc::clone(&self.0).acquire_owned().await;
        tokio::task::spawn_blocking(move || {
            let _permit = permit;
            work()
        })
        .await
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

pub struct Join<V: Clone> {
    running: Arc<Mutex<HashMap<String, Arc<OnceCell<V>>>>>,
}

impl<V: Clone> Default for Join<V> {
    fn default() -> Self {
        Self {
            running: Arc::default(),
        }
    }
}

struct Leave<V> {
    running: Arc<Mutex<HashMap<String, Arc<OnceCell<V>>>>>,
    key: String,
    cell: Arc<OnceCell<V>>,
}

impl<V> Drop for Leave<V> {
    fn drop(&mut self) {
        let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        if running
            .get(&self.key)
            .is_some_and(|entry| Arc::ptr_eq(entry, &self.cell))
        {
            running.remove(&self.key);
        }
    }
}

impl<V: Clone> Join<V> {
    pub async fn run(&self, key: &str, work: impl Future<Output = V>) -> V {
        let cell = {
            let mut running = self.running.lock().unwrap_or_else(|e| e.into_inner());
            Arc::clone(running.entry(key.to_owned()).or_default())
        };
        let leave = Leave {
            running: Arc::clone(&self.running),
            key: key.to_owned(),
            cell: Arc::clone(&cell),
        };
        cell.get_or_init(|| async {
            let value = work.await;
            drop(leave);
            value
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
