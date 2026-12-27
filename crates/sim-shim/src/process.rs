//! Processes, signals, timers, and the calls a program makes by number.

use crate::effect::effect;
use crate::path::Path;
use crate::wait;
use crate::{direct, finish, page, unmodelled};
use libc::{c_char, c_long, c_void};
use sim_page::{Class, Clock, Wait, slot, sys};
use std::ffi::CStr;
use std::sync::atomic::{
    AtomicUsize,
    Ordering::{Relaxed, SeqCst},
};

/// The process's `ITIMER_REAL`: its slot's index plus one.
static TIMER: AtomicUsize = AtomicUsize::new(0);

pub fn forget_timer() {
    TIMER.store(0, Relaxed);
}

/// Starts, restarts or (`first` = 0) stops the timer; returns the nanoseconds the old one had left and its interval.
fn set_timer(first: u64, interval: u64) -> (u64, u64) {
    let page = page();
    let old = match TIMER.swap(0, Relaxed) {
        0 => (0, 0),
        index => {
            let slot = &page.slots[index - 1];
            let left = slot
                .deadline
                .load(Relaxed)
                .saturating_sub(page.now(Clock::Mono));
            let interval = slot.interval.load(Relaxed);
            page.free_slot(index - 1);
            (left, interval)
        }
    };
    if first != 0 {
        let index = wait::claim(
            page,
            slot::WAITING,
            Wait::Itimer,
            Clock::Mono,
            page.now(Clock::Mono) + first,
        );
        page.slots[index].interval.store(interval, Relaxed);
        page.slots[index].signal.store(libc::SIGALRM as u32, SeqCst);
        TIMER.store(index + 1, Relaxed);
    }
    old
}

const fn from_timeval(time: libc::timeval) -> u64 {
    time.tv_sec as u64 * 1_000_000_000 + time.tv_usec as u64 * 1000
}

const fn to_timeval(nanos: u64) -> libc::timeval {
    libc::timeval {
        tv_sec: (nanos / 1_000_000_000) as i64,
        tv_usec: (nanos % 1_000_000_000 / 1000) as i64,
    }
}

pub unsafe fn next<T>(name: &CStr) -> T {
    unsafe {
        let symbol = libc::dlsym(libc::RTLD_NEXT, name.as_ptr());
        if symbol.is_null() {
            crate::die("libc lacks a function that the shim replaces");
        }
        std::mem::transmute_copy(&symbol)
    }
}

type Spawn = unsafe extern "C" fn(
    *mut libc::pid_t,
    *const c_char,
    *const c_void,
    *const c_void,
    *const *mut c_char,
    *const *mut c_char,
) -> i32;

fn spawns(program: &[u8], call: impl Fn() -> i32) -> i32 {
    let mut path = Path::new();
    path.push(program);
    effect(Class::Spawn, &path, 0, |_| call() as isize) as i32
}

export! {
    fn posix_spawn(
        pid: *mut libc::pid_t, program: *const c_char, actions: *const c_void, attributes: *const c_void,
        args: *const *mut c_char, env: *const *mut c_char,
    ) -> i32 {
        let real: Spawn = next(c"posix_spawn");
        spawns(CStr::from_ptr(program).to_bytes(), || real(pid, program, actions, attributes, args, env)).abs()
    }
    fn posix_spawnp(
        pid: *mut libc::pid_t, program: *const c_char, actions: *const c_void, attributes: *const c_void,
        args: *const *mut c_char, env: *const *mut c_char,
    ) -> i32 {
        let real: Spawn = next(c"posix_spawnp");
        spawns(CStr::from_ptr(program).to_bytes(), || real(pid, program, actions, attributes, args, env)).abs()
    }
    fn fork() -> libc::pid_t {
        let real: unsafe extern "C" fn() -> libc::pid_t = next(c"fork");
        let result = spawns(b"fork", || real());
        if result < -1 { finish(result as isize) as i32 } else { result }
    }
    fn kill(pid: libc::pid_t, signal: i32) -> i32 {
        let call = || sys!(SYS_kill, pid, signal);
        if signal == 0 {
            return finish(call()) as i32;
        }
        let mut path = Path::new();
        path.push(b"signal ");
        path.push_number(signal as u64);
        finish(effect(Class::Signal, &path, 0, |_| call())) as i32
    }

    fn setitimer(which: i32, new: *const libc::itimerval, old: *mut libc::itimerval) -> i32 {
        if which != libc::ITIMER_REAL {
            return finish(sys!(SYS_setitimer, which, new, old)) as i32;
        }
        let (left, interval) = if new.is_null() {
            (0, 0)
        } else {
            set_timer(from_timeval((*new).it_value), from_timeval((*new).it_interval))
        };
        if !old.is_null() {
            *old = libc::itimerval { it_value: to_timeval(left), it_interval: to_timeval(interval) };
        }
        0
    }
    fn alarm(seconds: u32) -> u32 {
        set_timer(u64::from(seconds) * 1_000_000_000, 0).0.div_ceil(1_000_000_000) as u32
    }

    fn sched_getaffinity(_pid: libc::pid_t, size: usize, set: *mut libc::cpu_set_t) -> i32 {
        let cpus = page().cpus.load(Relaxed) as usize;
        std::ptr::write_bytes(set.cast::<u8>(), 0, size);
        for cpu in 0..cpus.min(size * 8) {
            *set.cast::<u8>().add(cpu / 8) |= 1 << (cpu % 8);
        }
        0
    }

    fn timerfd_create(_clock: i32, _flags: i32) -> i32 {
        unmodelled("timerfd_create");
        finish(-(libc::ENOSYS as isize)) as i32
    }
    fn timer_create(_clock: libc::clockid_t, _event: *mut libc::sigevent, _timer: *mut libc::timer_t) -> i32 {
        unmodelled("timer_create");
        finish(-(libc::ENOSYS as isize)) as i32
    }
    fn sem_timedwait(_semaphore: *mut libc::sem_t, _time: *const libc::timespec) -> i32 {
        unmodelled("sem_timedwait");
        finish(-(libc::ENOSYS as isize)) as i32
    }
    fn sigtimedwait(_set: *const libc::sigset_t, _info: *mut libc::siginfo_t, _time: *const libc::timespec) -> i32 {
        unmodelled("sigtimedwait");
        finish(-(libc::ENOSYS as isize)) as i32
    }

    fn syscall(number: c_long, a: usize, b: usize, c: usize, d: usize, e: usize, f: usize) -> c_long {
        finish(direct::by_number(number, [a, b, c, d, e, f])) as c_long
    }
}
