use std::io::{self, Write};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::Thread;
use std::time::{Duration, Instant};

use agents::{LockUse, Locks};

pub(crate) const BOUND: Duration = Duration::from_secs(30);
const TICKS: u32 = 30;
const SAY_BOUND: Duration = Duration::from_secs(1);

#[derive(Debug, PartialEq, Eq)]
enum End {
    Hung { lock: &'static str, waiting: u64 },
    StopOverran,
}

#[derive(Default)]
struct Count {
    seen: [(u64, u32); 2],
    stopping: u32,
}

impl Count {
    fn tick(&mut self, locks: [LockUse; 2], stopping: bool) -> Option<End> {
        if stopping {
            self.stopping += 1;
        }
        for (lock, (taken, still)) in locks.iter().zip(&mut self.seen) {
            if lock.waiting > 0 && lock.taken == *taken {
                *still += 1;
            } else {
                (*taken, *still) = (lock.taken, 0);
            }
            if *still >= TICKS {
                return Some(End::Hung {
                    lock: lock.name,
                    waiting: lock.waiting,
                });
            }
        }
        (self.stopping > TICKS).then_some(End::StopOverran)
    }
}

pub(crate) struct Watchdog {
    stopping: Arc<AtomicBool>,
    thread: Thread,
}

impl Watchdog {
    pub(crate) fn start(locks: Arc<Locks>, bound: Duration) -> io::Result<Self> {
        let stopping = Arc::new(AtomicBool::new(false));
        let thread = std::thread::Builder::new()
            .name("rupd-watchdog".to_owned())
            .spawn({
                let (locks, stopping) = (Arc::clone(&locks), Arc::clone(&stopping));
                move || watch(&locks, &stopping, bound)
            })?
            .thread()
            .clone();
        locks.watch_from(thread.clone());
        Ok(Self { stopping, thread })
    }

    pub(crate) fn stdin_closed(&self) {
        self.stopping.store(true, Ordering::SeqCst);
        self.thread.unpark();
    }
}

fn watch(locks: &Locks, stopping: &AtomicBool, bound: Duration) {
    let mut count = Count::default();
    loop {
        let stopping = stopping.load(Ordering::SeqCst);
        let now = locks.in_use();
        match count.tick(now, stopping) {
            Some(End::Hung { lock, waiting }) => {
                say(format!(
                    "rupd: nobody took the {lock} lock for {bound:?} with {waiting} waiting; aborting for a crash report"
                ));
                std::process::abort();
            }
            Some(End::StopOverran) => {
                say(format!(
                    "rupd: still stopping {bound:?} after stdin closed; exiting"
                ));
                std::process::exit(1);
            }
            None if stopping || now.iter().any(|lock| lock.waiting > 0) => {
                std::thread::sleep(bound / TICKS);
            }
            None => std::thread::park(),
        }
    }
}

fn say(line: String) {
    let Ok(saying) = std::thread::Builder::new().spawn(move || {
        log::error!("{line}");
        let _ = writeln!(io::stderr(), "{line}");
    }) else {
        return;
    };
    let by = Instant::now() + SAY_BOUND;
    while !saying.is_finished() && Instant::now() < by {
        std::thread::sleep(Duration::from_millis(10));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn locks(taken: u64, waiting: u64) -> [LockUse; 2] {
        ["Rail", "runs"].map(|name| LockUse {
            name,
            taken,
            waiting,
        })
    }

    #[test]
    fn hw11669b_a_stop_past_its_bound_ends_while_the_locks_still_move() {
        let mut count = Count::default();
        for tick in 0..TICKS {
            assert_eq!(count.tick(locks(u64::from(tick), 1), true), None);
        }
        assert_eq!(
            count.tick(locks(u64::from(TICKS), 1), true),
            Some(End::StopOverran)
        );
    }

    #[test]
    fn hw11669c_a_lock_that_still_moves_never_counts_as_a_hang() {
        let mut count = Count::default();
        for tick in 1..TICKS * 10 {
            assert_eq!(count.tick(locks(u64::from(tick / 20), 1), false), None);
        }
        for _ in 0..TICKS * 10 {
            assert_eq!(count.tick(locks(20, 0), false), None);
        }
        for _ in 0..TICKS - 1 {
            assert_eq!(count.tick(locks(20, 2), false), None);
        }
        assert_eq!(
            count.tick(locks(20, 2), false),
            Some(End::Hung {
                lock: "Rail",
                waiting: 2
            })
        );
    }
}
