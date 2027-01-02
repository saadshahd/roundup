use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, TryLockError};
use std::thread::Thread;

use crate::rail_view::agent_lock;
use crate::{Agents, Shared, rail};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct LockUse {
    pub name: &'static str,
    pub taken: u64,
    pub waiting: u64,
}

#[derive(Default)]
struct Counts {
    taken: AtomicU64,
    waiting: AtomicU64,
}

impl Counts {
    fn read(&self, name: &'static str) -> LockUse {
        LockUse {
            name,
            taken: self.taken.load(Ordering::SeqCst),
            waiting: self.waiting.load(Ordering::SeqCst),
        }
    }
}

#[derive(Default)]
pub struct Locks {
    rail: Counts,
    runs: Counts,
    watcher: OnceLock<Thread>,
}

impl Locks {
    pub fn watch_from(&self, watcher: Thread) {
        self.watcher.get_or_init(|| watcher).unpark();
    }

    pub fn in_use(&self) -> [LockUse; 2] {
        [self.rail.read("Rail"), self.runs.read("runs")]
    }

    pub(crate) fn take_rail<'a, T>(&self, mutex: &'a Mutex<T>) -> MutexGuard<'a, T> {
        self.take(&self.rail, mutex)
    }

    pub(crate) fn take_runs<'a, T>(&self, mutex: &'a Mutex<T>) -> MutexGuard<'a, T> {
        self.take(&self.runs, mutex)
    }

    fn take<'a, T>(&self, counts: &Counts, mutex: &'a Mutex<T>) -> MutexGuard<'a, T> {
        let guard = match mutex.try_lock() {
            Ok(guard) => guard,
            Err(TryLockError::Poisoned(err)) => err.into_inner(),
            Err(TryLockError::WouldBlock) => {
                counts.waiting.fetch_add(1, Ordering::SeqCst);
                if let Some(watcher) = self.watcher.get() {
                    watcher.unpark();
                }
                let guard = agent_lock(mutex).unwrap_or_else(PoisonError::into_inner);
                counts.waiting.fetch_sub(1, Ordering::SeqCst);
                guard
            }
        };
        counts.taken.fetch_add(1, Ordering::SeqCst);
        guard
    }
}

impl Agents {
    pub fn locks(&self) -> Arc<Locks> {
        Arc::clone(&self.shared.rail_view.locks)
    }

    pub fn while_taking_runs(&self, work: impl FnOnce()) {
        let _runs = self.shared.runs();
        work();
    }

    pub fn while_taking_rail(&self, work: impl FnOnce()) {
        let _rail = self.shared.rail();
        work();
    }
}

pub(crate) struct RailGuard<'a> {
    guard: MutexGuard<'a, rail::Rail>,
    shared: &'a Shared,
    rows_written_before: u64,
    _publish: crate::rail_view::PublishAfter<'a>,
}

impl std::ops::Deref for RailGuard<'_> {
    type Target = rail::Rail;

    fn deref(&self) -> &Self::Target {
        &self.guard
    }
}

impl std::ops::DerefMut for RailGuard<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        self.shared.rail_view.touch();
        &mut self.guard
    }
}

impl Drop for RailGuard<'_> {
    fn drop(&mut self) {
        let rows_written = self.guard.rows_written();
        if rows_written != self.rows_written_before {
            self.shared.rail_view.durable.note(rows_written);
            self.shared.rail_view.touch();
        }
    }
}

impl Shared {
    pub(crate) fn rail(&self) -> RailGuard<'_> {
        let guard = self.rail_view.locks.take_rail(&self.rail);
        RailGuard {
            rows_written_before: guard.rows_written(),
            guard,
            shared: self,
            _publish: crate::rail_view::PublishAfter(self),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::{RecvTimeoutError, channel};
    use std::time::Duration;

    #[test]
    fn hw11669c_only_a_wait_wakes_the_watcher() {
        let locks = Arc::new(Locks::default());
        let (woke, wakes) = channel();
        let (ready, started) = channel();
        let watcher = crate::lane::thread("test", {
            let locks = Arc::clone(&locks);
            move || {
                ready.send(()).unwrap();
                while locks.in_use().iter().all(|lock| lock.waiting == 0) {
                    std::thread::park();
                    if woke.send(()).is_err() {
                        return;
                    }
                }
            }
        })
        .unwrap();
        started.recv().unwrap();
        locks.watch_from(watcher.thread().clone());
        wakes.recv_timeout(Duration::from_secs(5)).unwrap();

        let rail = Mutex::new(());
        drop(locks.take_rail(&rail));
        let first = locks.take_rail(&rail);
        assert_eq!(
            wakes.recv_timeout(Duration::from_millis(50)),
            Err(RecvTimeoutError::Timeout),
            "a lock nobody waits for woke the watcher"
        );

        std::thread::scope(|scope| {
            scope.spawn(|| drop(locks.take_rail(&rail)));
            wakes.recv_timeout(Duration::from_secs(5)).unwrap();
            assert_eq!(locks.in_use()[0].waiting, 1);
            drop(first);
        });
        watcher.join().unwrap();
        assert_eq!(
            locks.in_use(),
            [
                LockUse {
                    name: "Rail",
                    taken: 3,
                    waiting: 0
                },
                LockUse {
                    name: "runs",
                    taken: 0,
                    waiting: 0
                },
            ]
        );
    }
}
