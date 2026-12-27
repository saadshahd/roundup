//! Reading the time.

use crate::wait::{clock_of, timespec};
use crate::{finish, page};
use sim_page::{Clock, sys};

/// Processor time reads as this part of the time gone by: a steady small load, the same in every run.
const IDLE: u64 = 1000;

export! {
    fn clock_gettime(id: libc::clockid_t, time: *mut libc::timespec) -> i32 {
        if matches!(id, libc::CLOCK_PROCESS_CPUTIME_ID | libc::CLOCK_THREAD_CPUTIME_ID) {
            *time = timespec(page().read(Clock::Mono) / IDLE);
            return 0;
        }
        let Some(clock) = clock_of(id) else { return finish(sys!(SYS_clock_gettime, id, time)) as i32 };
        *time = timespec(page().read(clock));
        0
    }

    fn gettimeofday(time: *mut libc::timeval, _zone: *mut libc::c_void) -> i32 {
        if !time.is_null() {
            let now = timespec(page().read(Clock::Wall));
            *time = libc::timeval { tv_sec: now.tv_sec, tv_usec: now.tv_nsec / 1000 };
        }
        0
    }

    fn time(time: *mut libc::time_t) -> libc::time_t {
        let now = timespec(page().read(Clock::Wall)).tv_sec;
        if !time.is_null() {
            *time = now;
        }
        now
    }

    fn timespec_get(time: *mut libc::timespec, base: i32) -> i32 {
        *time = timespec(page().read(Clock::Wall));
        base
    }
}
