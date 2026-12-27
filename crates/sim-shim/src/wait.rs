//! Waits that end when virtual time passes.
//!
//! A timed wait shows its deadline in a slot of the page and then waits in the kernel without a time limit. The world
//! moves the clock only while every thread is blocked, marks the slot and sends [`WAKE`], which ends the wait.

use crate::{finish, page};
use sim_page::{Clock, Page, SLOTS, WAKE, Wait, slot, sys};
use std::ptr::null_mut;
use std::sync::atomic::Ordering::{Relaxed, SeqCst};

const EINTR: isize = -(libc::EINTR as isize);

extern "C" fn woken(_: i32) {}

extern "C" fn spun(_: i32) {
    crate::unmodelled("a thread that runs without end");
    unsafe { sys!(SYS_exit_group, 97) };
}

pub fn accept_signals() {
    unsafe {
        let mut action = std::mem::zeroed::<libc::sigaction>();
        action.sa_flags = libc::SA_ONSTACK;
        for (signal, handler) in [(WAKE, woken as extern "C" fn(i32)), (libc::SIGXCPU, spun)] {
            action.sa_sigaction = handler as *const () as usize;
            libc::sigaction(signal, &raw const action, null_mut());
        }
        let mut set = std::mem::zeroed::<libc::sigset_t>();
        libc::sigaddset(&raw mut set, WAKE);
        sys!(SYS_rt_sigprocmask, libc::SIG_UNBLOCK, &raw const set, 0, 8);
    }
}

/// Never returns: the world has lost power, or the process was killed.
pub fn park_forever() -> ! {
    loop {
        unsafe { sys!(SYS_ppoll, 0, 0, 0, 0, 0) };
    }
}

/// Lets another thread run first, now and then, as the seed says.
pub fn shuffle(page: &Page) {
    let chance = page.shuffle.load(Relaxed);
    if chance == 0 {
        return;
    }
    let mut state = page.shuffle_state.load(Relaxed);
    state ^= state << 13;
    state ^= state >> 7;
    state ^= state << 17;
    page.shuffle_state.store(state, Relaxed);
    if (state >> 24) & 0xffff < u64::from(chance) {
        unsafe { sys!(SYS_sched_yield) };
    }
}

pub fn claim(page: &Page, state: u32, wait: Wait, clock: Clock, deadline: u64) -> usize {
    let (pid, tid) = unsafe { (sys!(SYS_getpid) as u32, sys!(SYS_gettid) as u32) };
    let first = tid as usize % SLOTS;
    let index = (0..SLOTS)
        .map(|step| (first + step) % SLOTS)
        .find(|index| {
            page.slots[*index]
                .state
                .compare_exchange(slot::FREE, state, SeqCst, SeqCst)
                .is_ok()
        })
        .unwrap_or_else(|| crate::die("more timed waits than slots"));
    let claimed = &page.slots[index];
    claimed.clock.store(clock as u32, Relaxed);
    claimed.pid.store(pid, Relaxed);
    claimed.tid.store(tid, Relaxed);
    claimed.deadline.store(deadline, Relaxed);
    claimed.wait.store(wait as u32, Relaxed);
    claimed.signal.store(0, Relaxed);
    claimed.interval.store(0, Relaxed);
    claimed.effect.store(0, Relaxed);
    page.show_slot(index);
    index
}

/// Runs `block`, a system call without a time limit, until it returns or `clock` reads `deadline` (then `None`).
pub fn until(
    wait: Wait,
    clock: Clock,
    deadline: u64,
    mut block: impl FnMut() -> isize,
) -> Option<isize> {
    let page = page();
    if page.power_lost.load(SeqCst) != 0 {
        park_forever();
    }
    shuffle(page);
    let index = claim(page, slot::WAITING, wait, clock, deadline);
    let result = block();
    let fired = page.slots[index].state.load(SeqCst) == slot::FIRED;
    page.free_slot(index);
    (!(fired && result == EINTR)).then_some(result)
}

/// Sleeps; a signal ends it early with the time left.
fn sleep_until(wait: Wait, clock: Clock, deadline: u64) -> Result<(), u64> {
    match until(wait, clock, deadline, || unsafe {
        sys!(SYS_ppoll, 0, 0, 0, 0, 0)
    }) {
        None => Ok(()),
        Some(_) => Err(deadline.saturating_sub(page().now(clock))),
    }
}

pub fn sleep_for(wait: Wait, nanos: u64) {
    let deadline = page().now(Clock::Mono) + nanos;
    while sleep_until(wait, Clock::Mono, deadline).is_err() {}
}

/// Stands still at an effect until the world lets go.
pub fn park(effect: u64) {
    let page = page();
    let index = claim(page, slot::PARKED, Wait::Delay, Clock::Mono, u64::MAX);
    page.slots[index].effect.store(effect, SeqCst);
    while page.slots[index].state.load(SeqCst) == slot::PARKED {
        unsafe { sys!(SYS_ppoll, 0, 0, 0, 0, 0) };
    }
    page.free_slot(index);
}

pub fn clock_of(id: libc::clockid_t) -> Option<Clock> {
    match id {
        libc::CLOCK_REALTIME
        | libc::CLOCK_REALTIME_COARSE
        | libc::CLOCK_REALTIME_ALARM
        | libc::CLOCK_TAI => Some(Clock::Wall),
        libc::CLOCK_MONOTONIC | libc::CLOCK_MONOTONIC_RAW | libc::CLOCK_MONOTONIC_COARSE => {
            Some(Clock::Mono)
        }
        libc::CLOCK_BOOTTIME | libc::CLOCK_BOOTTIME_ALARM => Some(Clock::Boot),
        _ => None,
    }
}

/// The nanoseconds of a time; `None` where the kernel would answer EINVAL.
pub fn nanos(time: &libc::timespec) -> Option<u64> {
    let seconds = u64::try_from(time.tv_sec).ok()?;
    let rest = u64::try_from(time.tv_nsec)
        .ok()
        .filter(|rest| *rest < 1_000_000_000)?;
    Some(seconds.saturating_mul(1_000_000_000).saturating_add(rest))
}

pub const fn timespec(nanos: u64) -> libc::timespec {
    libc::timespec {
        tv_sec: (nanos / 1_000_000_000) as i64,
        tv_nsec: (nanos % 1_000_000_000) as i64,
    }
}

fn after(nanos: u64) -> u64 {
    page().now(Clock::Mono).saturating_add(nanos)
}

const INVALID: isize = -(libc::EINVAL as isize);

/// A signal mask that lets [`WAKE`] through.
struct Mask([u64; 1]);

impl Mask {
    unsafe fn from(mask: *const libc::sigset_t) -> Self {
        Self([unsafe { *mask.cast::<u64>() } & !(1 << (WAKE - 1))])
    }
}

unsafe fn epoll(
    fd: i32,
    events: *mut libc::epoll_event,
    max: i32,
    nanos: Option<u64>,
    mask: *const libc::sigset_t,
) -> isize {
    let own = (!mask.is_null()).then(|| unsafe { Mask::from(mask) });
    let mask = own
        .as_ref()
        .map_or(std::ptr::null(), |mask| mask.0.as_ptr());
    let wait = |limit: i32| unsafe { sys!(SYS_epoll_pwait, fd, events, max, limit, mask, 8) };
    match nanos {
        None => wait(-1),
        Some(0) => wait(0),
        Some(nanos) => until(Wait::Epoll, Clock::Mono, after(nanos), || wait(-1)).unwrap_or(0),
    }
}

fn millis(millis: i32) -> Option<u64> {
    u64::try_from(millis).ok().map(|millis| millis * 1_000_000)
}

unsafe fn poll_for(
    fds: *mut libc::pollfd,
    count: libc::nfds_t,
    nanos: Option<u64>,
    mask: *const libc::sigset_t,
) -> isize {
    let own = (!mask.is_null()).then(|| unsafe { Mask::from(mask) });
    let mask = own
        .as_ref()
        .map_or(std::ptr::null(), |mask| mask.0.as_ptr());
    let wait = |limit: *mut libc::timespec| unsafe { sys!(SYS_ppoll, fds, count, limit, mask, 8) };
    match nanos {
        None => wait(null_mut()),
        Some(0) => wait(&mut timespec(0)),
        Some(nanos) => {
            let kind = if count == 0 { Wait::Sleep } else { Wait::Poll };
            until(kind, Clock::Mono, after(nanos), || wait(null_mut())).unwrap_or_else(|| {
                for index in 0..count as usize {
                    unsafe { (*fds.add(index)).revents = 0 };
                }
                0
            })
        }
    }
}

unsafe fn select_for(
    count: i32,
    sets: [*mut libc::fd_set; 3],
    nanos: Option<u64>,
    mask: *const libc::sigset_t,
) -> isize {
    let own = (!mask.is_null()).then(|| unsafe { Mask::from(mask) });
    let pair = own.as_ref().map(|mask| [mask.0.as_ptr() as usize, 8]);
    let pair = pair.as_ref().map_or(std::ptr::null(), |pair| pair.as_ptr());
    let wait = |limit: *mut libc::timespec| unsafe {
        sys!(SYS_pselect6, count, sets[0], sets[1], sets[2], limit, pair)
    };
    match nanos {
        None => wait(null_mut()),
        Some(0) => wait(&mut timespec(0)),
        Some(nanos) => until(Wait::Select, Clock::Mono, after(nanos), || wait(null_mut()))
            .unwrap_or_else(|| {
                for set in sets.into_iter().filter(|set| !set.is_null()) {
                    unsafe {
                        std::ptr::write_bytes(
                            set.cast::<u8>(),
                            0,
                            (count as usize).div_ceil(64) * 8,
                        )
                    };
                }
                0
            }),
    }
}

/// The optional time limit of a call; `Err` where the kernel would answer EINVAL.
unsafe fn limit(time: *const libc::timespec) -> Result<Option<u64>, isize> {
    if time.is_null() {
        return Ok(None);
    }
    nanos(unsafe { &*time }).map(Some).ok_or(INVALID)
}

unsafe fn nap(clock: Clock, deadline: u64, left: *mut libc::timespec) -> isize {
    match sleep_until(Wait::Sleep, clock, deadline) {
        Ok(()) => 0,
        Err(rest) => {
            if !left.is_null() {
                unsafe { *left = timespec(rest) };
            }
            EINTR
        }
    }
}

export! {
    fn epoll_wait(fd: i32, events: *mut libc::epoll_event, max: i32, limit: i32) -> i32 {
        finish(epoll(fd, events, max, millis(limit), std::ptr::null())) as i32
    }

    fn epoll_pwait(fd: i32, events: *mut libc::epoll_event, max: i32, limit: i32, mask: *const libc::sigset_t) -> i32 {
        finish(epoll(fd, events, max, millis(limit), mask)) as i32
    }

    fn epoll_pwait2(
        fd: i32, events: *mut libc::epoll_event, max: i32, time: *const libc::timespec, mask: *const libc::sigset_t,
    ) -> i32 {
        let result = match limit(time) {
            Ok(nanos) => epoll(fd, events, max, nanos, mask),
            Err(error) => error,
        };
        finish(result) as i32
    }

    fn poll(fds: *mut libc::pollfd, count: libc::nfds_t, limit: i32) -> i32 {
        finish(poll_for(fds, count, millis(limit), std::ptr::null())) as i32
    }

    fn __poll_chk(fds: *mut libc::pollfd, count: libc::nfds_t, limit: i32, _size: usize) -> i32 {
        poll(fds, count, limit)
    }

    fn ppoll(
        fds: *mut libc::pollfd, count: libc::nfds_t, time: *const libc::timespec, mask: *const libc::sigset_t,
    ) -> i32 {
        let result = match limit(time) {
            Ok(nanos) => poll_for(fds, count, nanos, mask),
            Err(error) => error,
        };
        finish(result) as i32
    }

    fn select(
        count: i32, read: *mut libc::fd_set, write: *mut libc::fd_set, except: *mut libc::fd_set,
        time: *mut libc::timeval,
    ) -> i32 {
        let start = page().now(Clock::Mono);
        let nanos = (!time.is_null()).then(|| (*time).tv_sec as u64 * 1_000_000_000 + (*time).tv_usec as u64 * 1000);
        let result = select_for(count, [read, write, except], nanos, std::ptr::null());
        if let Some(nanos) = nanos {
            let left = nanos.saturating_sub(page().now(Clock::Mono) - start);
            *time = libc::timeval { tv_sec: (left / 1_000_000_000) as i64, tv_usec: (left % 1_000_000_000 / 1000) as i64 };
        }
        finish(result) as i32
    }

    fn pselect(
        count: i32, read: *mut libc::fd_set, write: *mut libc::fd_set, except: *mut libc::fd_set,
        time: *const libc::timespec, mask: *const libc::sigset_t,
    ) -> i32 {
        let result = match limit(time) {
            Ok(nanos) => select_for(count, [read, write, except], nanos, mask),
            Err(error) => error,
        };
        finish(result) as i32
    }

    fn nanosleep(time: *const libc::timespec, left: *mut libc::timespec) -> i32 {
        let result = nanos(&*time).map_or(INVALID, |nanos| nap(Clock::Mono, after(nanos), left));
        finish(result) as i32
    }

    fn clock_nanosleep(id: libc::clockid_t, flags: i32, time: *const libc::timespec, left: *mut libc::timespec) -> i32 {
        let (Some(clock), Some(nanos)) = (clock_of(id), nanos(&*time)) else { return libc::EINVAL };
        let result = if flags & libc::TIMER_ABSTIME != 0 {
            nap(clock, nanos, null_mut())
        } else {
            nap(Clock::Mono, after(nanos), left)
        };
        -result as i32
    }

    fn usleep(micros: libc::useconds_t) -> i32 {
        finish(nap(Clock::Mono, after(u64::from(micros) * 1000), null_mut())) as i32
    }

    fn sleep(seconds: u32) -> u32 {
        sleep_until(Wait::Sleep, Clock::Mono, after(u64::from(seconds) * 1_000_000_000))
            .map_or_else(|left| left.div_ceil(1_000_000_000) as u32, |()| 0)
    }
}

/// The futex call, whose waits may have a time limit.
pub unsafe fn futex(args: [usize; 6]) -> isize {
    let operation = args[1] as i32;
    let time = args[3] as *const libc::timespec;
    let endless = |operation: usize| {
        let mut args = args;
        args[1] = operation;
        args[3] = 0;
        unsafe { sim_page::raw::call(libc::SYS_futex, args) }
    };
    let clock = if operation & libc::FUTEX_CLOCK_REALTIME != 0 {
        Clock::Wall
    } else {
        Clock::Mono
    };
    let (clock, relative) = match operation
        & !(libc::FUTEX_PRIVATE_FLAG | libc::FUTEX_CLOCK_REALTIME)
    {
        libc::FUTEX_WAIT => (Clock::Mono, true),
        libc::FUTEX_WAIT_BITSET | libc::FUTEX_WAIT_REQUEUE_PI | FUTEX_LOCK_PI2 => (clock, false),
        libc::FUTEX_LOCK_PI => (Clock::Wall, false),
        _ => return unsafe { sim_page::raw::call(libc::SYS_futex, args) },
    };
    if time.is_null() {
        return endless(args[1]);
    }
    let Some(nanos) = nanos(unsafe { &*time }) else {
        return INVALID;
    };
    let deadline = if relative { after(nanos) } else { nanos };
    until(Wait::Futex, clock, deadline, || endless(args[1])).unwrap_or(-(libc::ETIMEDOUT as isize))
}

const FUTEX_LOCK_PI2: i32 = 13;
