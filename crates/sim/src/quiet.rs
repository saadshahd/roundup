use crate::{isolate, proc};
use nix::pty::{OpenptyResult, openpty};
use nix::sys::termios::{FlushArg, tcflush};
use sim_page::{Clock, Page, WAKE, Wait, slot};
use std::collections::{BTreeMap, HashMap};
use std::os::fd::AsRawFd;
use std::sync::atomic::Ordering::SeqCst;
use std::time::{Duration, Instant};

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
    line: Option<OpenptyResult>,
}

struct Fired {
    index: usize,
    tid: u32,
    tries: u32,
    armed: usize,
}

const KERNEL_PATIENCE: Duration = Duration::from_secs(20);

pub(crate) struct Due {
    pub at: u64,
    index: usize,
}

fn wait_for_kernel() {
    let start = Instant::now();
    while proc::any_busy() {
        assert!(
            start.elapsed() < KERNEL_PATIENCE,
            "threads that never block:\n{}",
            proc::runnable()
        );
        std::thread::yield_now();
    }
}

impl Quiet {
    pub fn settle(&mut self, page: &Page) {
        if let Some(fired) = self.fired.take_if(|fired| {
            let slot = &page.slots[fired.index];
            slot.state.load(SeqCst) != slot::FIRED
        }) {
            let slot = &page.slots[fired.index];
            let again =
                slot.state.load(SeqCst) == slot::WAITING && slot.tid.load(SeqCst) == fired.tid;
            if again && page.armed().count() == fired.armed && page.typed.load(SeqCst) == 0 {
                return;
            }
        }
        loop {
            if proc::any_busy() {
                isolate::behind_all(wait_for_kernel).expect("the priority of the world");
            }
            if page.typed.swap(0, SeqCst) == 0 {
                return;
            }
            self.wait_for_terminals();
        }
    }

    fn wait_for_terminals(&mut self) {
        let line = self
            .line
            .get_or_insert_with(|| openpty(None, None).expect("a Terminal for the world"));
        for _ in 0..2 {
            nix::unistd::write(&line.master, b"\n").expect("the world's Terminal");
            let mut came = libc::pollfd {
                fd: line.slave.as_raw_fd(),
                events: libc::POLLIN,
                revents: 0,
            };
            let patience = KERNEL_PATIENCE.as_millis() as i32;
            let count = unsafe { libc::poll(&raw mut came, 1, patience) };
            assert_eq!(count, 1, "what is typed in a Terminal never arrives");
            tcflush(&line.slave, FlushArg::TCIOFLUSH).expect("the world's Terminal");
        }
    }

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
