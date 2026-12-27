//! Condition variables.
//!
//! glibc's own wait on a futex inside libc, where the shim cannot give the wait a virtual deadline. Mixing one replaced
//! wait with glibc's signals would break its layout, so the whole family is here: a counter that every signal moves.

use crate::wait::{self, clock_of};
use sim_page::{Clock, Wait, sys};
use std::sync::atomic::{AtomicU32, Ordering::SeqCst};

#[repr(C)]
struct Cond {
    counter: AtomicU32,
    waiters: AtomicU32,
    /// The clock of `pthread_cond_timedwait`; zero is the wall clock, as in `PTHREAD_COND_INITIALIZER`.
    clock: AtomicU32,
}

unsafe fn wait_on(
    cond: *mut libc::pthread_cond_t,
    mutex: *mut libc::pthread_mutex_t,
    limit: Option<(Clock, u64)>,
) -> i32 {
    unsafe {
        let cond = &*cond.cast::<Cond>();
        let seen = cond.counter.load(SeqCst);
        cond.waiters.fetch_add(1, SeqCst);
        let error = libc::pthread_mutex_unlock(mutex);
        if error != 0 {
            cond.waiters.fetch_sub(1, SeqCst);
            return error;
        }
        let block = || sys!(SYS_futex, cond.counter.as_ptr(), libc::FUTEX_WAIT, seen, 0);
        let ended = match limit {
            None => Some(block()),
            Some((clock, deadline)) => wait::until(Wait::Cond, clock, deadline, block),
        };
        cond.waiters.fetch_sub(1, SeqCst);
        let error = libc::pthread_mutex_lock(mutex);
        match (error, ended) {
            (0, None) => libc::ETIMEDOUT,
            (error, _) => error,
        }
    }
}

unsafe fn wake(cond: *mut libc::pthread_cond_t, count: i32) -> i32 {
    unsafe {
        let cond = &*cond.cast::<Cond>();
        if cond.waiters.load(SeqCst) != 0 {
            cond.counter.fetch_add(1, SeqCst);
            sys!(SYS_futex, cond.counter.as_ptr(), libc::FUTEX_WAKE, count);
        }
        0
    }
}

export! {
    fn pthread_cond_init(cond: *mut libc::pthread_cond_t, attributes: *const libc::pthread_condattr_t) -> i32 {
        let mut id = libc::CLOCK_REALTIME;
        if !attributes.is_null() {
            libc::pthread_condattr_getclock(attributes, &raw mut id);
        }
        cond.cast::<Cond>().write(Cond {
            counter: AtomicU32::new(0),
            waiters: AtomicU32::new(0),
            clock: AtomicU32::new(u32::from(id == libc::CLOCK_MONOTONIC)),
        });
        0
    }

    fn pthread_cond_destroy(_cond: *mut libc::pthread_cond_t) -> i32 {
        0
    }

    fn pthread_cond_wait(cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t) -> i32 {
        wait_on(cond, mutex, None)
    }

    fn pthread_cond_timedwait(
        cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t, time: *const libc::timespec,
    ) -> i32 {
        let clock = if (*cond.cast::<Cond>()).clock.load(SeqCst) == 0 { Clock::Wall } else { Clock::Mono };
        let Some(deadline) = wait::nanos(&*time) else { return libc::EINVAL };
        wait_on(cond, mutex, Some((clock, deadline)))
    }

    fn pthread_cond_clockwait(
        cond: *mut libc::pthread_cond_t, mutex: *mut libc::pthread_mutex_t, id: libc::clockid_t,
        time: *const libc::timespec,
    ) -> i32 {
        let (Some(clock), Some(deadline)) = (clock_of(id), wait::nanos(&*time)) else { return libc::EINVAL };
        wait_on(cond, mutex, Some((clock, deadline)))
    }

    fn pthread_cond_signal(cond: *mut libc::pthread_cond_t) -> i32 {
        wake(cond, 1)
    }

    fn pthread_cond_broadcast(cond: *mut libc::pthread_cond_t) -> i32 {
        wake(cond, i32::MAX)
    }
}
