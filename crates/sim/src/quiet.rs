//! Moves the clock when nothing else can happen.
//!
//! The world shares its CPU with its processes and has the lower real-time priority, so whenever it runs, no other
//! thread is runnable. What remains is a thread that waits for the kernel's own work (a page from the disk, the end of
//! a grace period), which looks the same from here: [`Quiet::settle`] looks for those, except right after a wake whose
//! thread went back to a timed wait of its own.

use crate::proc;
use sim_page::{Clock, Page, WAKE, Wait, slot};
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

/// Which thread woke, and from what wait: `program/thread`.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Waker {
    pub thread: String,
    pub wait: Wait,
}

#[derive(Default)]
pub(crate) struct Quiet {
    fired: Option<Fired>,
    names: HashMap<(u32, u32), String>,
    pub wakes: BTreeMap<Waker, u64>,
}

struct Fired {
    index: usize,
    tid: u32,
    tries: u32,
    armed: usize,
}

/// The kernel may keep a thread for so long in real time.
const KERNEL_PATIENCE: Duration = Duration::from_secs(20);

/// A deadline of some thread, on the monotonic clock.
pub(crate) struct Due {
    pub at: u64,
    index: usize,
}

impl Quiet {
    /// Returns once every process is blocked.
    pub fn settle(&mut self, page: &Page) {
        if let Some(fired) = self.fired.take_if(|fired| {
            let slot = &page.slots[fired.index];
            slot.state.load(SeqCst) != slot::FIRED
        }) {
            let slot = &page.slots[fired.index];
            let again =
                slot.state.load(SeqCst) == slot::WAITING && slot.tid.load(SeqCst) == fired.tid;
            if again && page.armed().count() == fired.armed {
                return;
            }
        }
        let start = Instant::now();
        loop {
            if !proc::any_busy() {
                return;
            }
            assert!(
                start.elapsed() < KERNEL_PATIENCE,
                "threads that never block:\n{}",
                proc::runnable()
            );
            std::thread::sleep(Duration::from_micros(20));
        }
    }

    /// The earliest deadline of any thread.
    pub fn earliest(page: &Page) -> Option<Due> {
        page.armed()
            .filter(|index| {
                matches!(
                    page.slots[*index].state.load(SeqCst),
                    slot::WAITING | slot::FIRED
                )
            })
            .map(|index| {
                let slot = &page.slots[index];
                let clock = Clock::from_u32(slot.clock.load(SeqCst));
                Due {
                    at: page.to_mono(slot.deadline.load(SeqCst), clock),
                    index,
                }
            })
            .min_by_key(|due| due.at)
    }

    pub fn parked(page: &Page) -> Option<usize> {
        page.armed()
            .find(|index| page.slots[*index].state.load(SeqCst) == slot::PARKED)
    }

    /// Ends the wait that is due. The woken thread runs before this returns, until everything is blocked again.
    pub fn fire(&mut self, page: &Page, due: &Due) -> (u32, Wait) {
        let slot = &page.slots[due.index];
        let (pid, tid) = (slot.pid.load(SeqCst), slot.tid.load(SeqCst));
        let wait = Wait::from_u32(slot.wait.load(SeqCst)).expect("a kind of wait");
        let armed = page.armed().count();
        if !matches!(proc::state(pid as i32, tid as i32), Some(state) if state != b'Z' && state != b'X')
        {
            page.free_slot(due.index);
            return (pid, wait);
        }
        let name = self
            .names
            .entry((pid, tid))
            .or_insert_with(|| proc::thread_name(pid as i32, tid as i32));
        *self
            .wakes
            .entry(Waker {
                thread: name.clone(),
                wait,
            })
            .or_default() += 1;

        let signal = slot.signal.load(SeqCst) as i32;
        if signal != 0 {
            match slot.interval.load(SeqCst) {
                0 => page.free_slot(due.index),
                interval => {
                    slot.deadline.fetch_add(interval, SeqCst);
                }
            }
            unsafe { libc::kill(pid as i32, signal) };
            return (pid, wait);
        }
        let tries = match &self.fired {
            Some(fired) if fired.index == due.index && fired.tid == tid => fired.tries + 1,
            _ => 1,
        };
        assert!(
            tries < 100,
            "thread {name} {pid}/{tid} does not end its wait in {}",
            wait.text()
        );
        self.fired = Some(Fired {
            index: due.index,
            tid,
            tries,
            armed,
        });
        slot.state.store(slot::FIRED, SeqCst);
        unsafe { libc::syscall(libc::SYS_tgkill, pid, tid, WAKE) };
        (pid, wait)
    }

    pub fn forget(&mut self) {
        self.fired = None;
        self.names.clear();
    }
}
