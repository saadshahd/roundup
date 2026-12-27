//! Effects: what a process does that outlives it or reaches another process.
//!
//! The target's effects are numbered in order, and a fault can stand at any of them. The world's other processes only
//! feel what holds for the whole machine: a full or broken disk, and a power loss. Files outside the world's root are
//! not on its disk, so what happens to them is no effect.

use crate::path::{self, Path};
use crate::{is_target, page, wait};
use sim_page::{Class, Clock, Fault, Page, RING, Wait, action, fault, sys, when};
use std::sync::atomic::Ordering::{Relaxed, SeqCst};

/// How much of an effect to do; only writes and sends can stop half way.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Whole,
    Half,
}

pub fn effect(class: Class, path: &Path, len: usize, mut run: impl FnMut(Part) -> isize) -> isize {
    let page = page();
    if page.power_lost.load(SeqCst) != 0 {
        wait::park_forever();
    }
    wait::shuffle(page);
    let root = path::root(page);
    let name = match path.bytes().strip_prefix(root.bytes()) {
        Some(name) => name,
        // A file outside the world's disk, such as a log of `World::spawn` or `/dev/null`.
        None if path.bytes().starts_with(b"/") => return run(Part::Whole),
        None => path.bytes(),
    };
    let number = if is_target() {
        record(page, class, name, len)
    } else {
        0
    };

    let mut after = None;
    let mut part = Part::Whole;
    for fault in &page.faults {
        let state = fault.state.load(SeqCst);
        let triggered =
            state == fault::ARMED && number != 0 && triggers(fault, number, class, name);
        if triggered {
            fault.hit.store(number, SeqCst);
        }
        if fault.action.load(Relaxed) == action::ERRNO {
            if triggered {
                let window = fault.window.load(Relaxed);
                fault
                    .until
                    .store(page.now(Clock::Mono).saturating_add(window), Relaxed);
                fault.state.store(fault::ACTIVE, SeqCst);
            }
            if (triggered || state == fault::ACTIVE) && fails(page, fault, class, name) {
                return -(fault.errno.load(Relaxed) as isize);
            }
        } else if triggered {
            fault.state.store(fault::SPENT, SeqCst);
            match fault.when.load(Relaxed) {
                when::BEFORE => act(fault, number),
                moment => {
                    after = Some(fault);
                    if moment == when::DURING && len > 1 {
                        part = Part::Half;
                    }
                }
            }
        }
    }
    let result = run(part);
    if let Some(fault) = after {
        act(fault, number);
    }
    result
}

fn record(page: &Page, class: Class, name: &[u8], len: usize) -> u64 {
    let number = page.effects.fetch_add(1, SeqCst) + 1;
    let entry = &page.ring[number as usize % RING];
    entry.mono.store(page.now(Clock::Mono), Relaxed);
    entry.class.store(class as u32, Relaxed);
    entry.len.store(len as u32, Relaxed);
    unsafe {
        entry.pid.store(sys!(SYS_getpid) as u32, Relaxed);
        entry.tid.store(sys!(SYS_gettid) as u32, Relaxed);
    }
    sim_page::put(
        &entry.path,
        &name[name.len().saturating_sub(sim_page::PATH - 1)..],
    );
    entry.n.store(number, SeqCst);
    number
}

fn matches(fault: &Fault, class: Class, name: &[u8]) -> bool {
    let classes = fault.classes.load(Relaxed);
    let mut buffer = [0; 64];
    let wanted = sim_page::get(&fault.path, &mut buffer);
    (classes == 0 || classes & class.bit() != 0)
        && (wanted.is_empty() || name.windows(wanted.len()).any(|part| part == wanted))
}

fn triggers(fault: &Fault, number: u64, class: Class, name: &[u8]) -> bool {
    if number < fault.at.load(Relaxed) || !matches(fault, class, name) {
        return false;
    }
    let skip = fault.skip.load(Relaxed);
    if skip != 0 {
        fault.skip.store(skip - 1, Relaxed);
    }
    skip == 0
}

/// Whether an active errno fault hits this effect; ends the fault when its count or window is used up.
fn fails(page: &Page, fault: &Fault, class: Class, name: &[u8]) -> bool {
    let (count, window) = (fault.count.load(Relaxed), fault.window.load(Relaxed));
    if window != 0 && page.now(Clock::Mono) >= fault.until.load(Relaxed) {
        fault.state.store(fault::SPENT, SeqCst);
        return false;
    }
    if !matches(fault, class, name) {
        return false;
    }
    let hits = u64::from(fault.hits.fetch_add(1, SeqCst)) + 1;
    if count != 0 && hits >= count {
        fault.state.store(fault::SPENT, SeqCst);
    }
    true
}

fn act(fault: &Fault, number: u64) {
    let page = page();
    match fault.action.load(Relaxed) {
        action::KILL => unsafe {
            sys!(SYS_kill, sys!(SYS_getpid), libc::SIGKILL);
            wait::park_forever();
        },
        action::POWER => {
            page.power_lost.store(1, SeqCst);
            wait::park_forever();
        }
        action::DELAY => wait::sleep_for(Wait::Delay, fault.delay.load(Relaxed)),
        action::PARK => wait::park(number),
        _ => crate::die("a fault with an unknown action"),
    }
}
