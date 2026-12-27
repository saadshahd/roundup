//! System calls that a program makes by number, through `syscall` or with its own instruction (Rust's `rustix`).
//!
//! For the second kind the kernel's syscall user dispatch turns each call from the program's own code into `SIGSYS`,
//! whose handler makes the call. Shared libraries lie above [`LIBRARIES`]; libc's calls and the shim's go through.

use crate::process::next;
use crate::{files, page, process, random, sockets, time, unmodelled, wait};
use libc::{c_int, c_long, c_void};
use sim_page::{raw, sys};
use std::sync::atomic::Ordering::Relaxed;

const LIBRARIES: usize = 0x7000_0000_0000;
const PR_SET_SYSCALL_USER_DISPATCH: c_int = 59;
const PR_SYS_DISPATCH_ON: c_int = 1;
const PR_GET_AUXV: usize = 0x4155_5856;

type Start = extern "C" fn(*mut c_void) -> *mut c_void;

/// Turns dispatch on for this thread; a new thread and a forked child begin without it.
pub fn dispatch() {
    const TOP: usize = 0x7fff_ffff_f000;
    let result = unsafe {
        sys!(
            SYS_prctl,
            PR_SET_SYSCALL_USER_DISPATCH,
            PR_SYS_DISPATCH_ON,
            LIBRARIES,
            TOP - LIBRARIES,
            0
        )
    };
    if result != 0 {
        crate::die("the kernel lacks syscall user dispatch");
    }
}

pub fn catch() {
    unsafe {
        let mut action = std::mem::zeroed::<libc::sigaction>();
        action.sa_sigaction = caught as *const () as usize;
        action.sa_flags = libc::SA_SIGINFO | libc::SA_NODEFER;
        libc::sigaction(libc::SIGSYS, &raw const action, std::ptr::null_mut());
    }
    dispatch();
}

extern "C" fn caught(_: c_int, _: *mut libc::siginfo_t, context: *mut c_void) {
    unsafe {
        let registers = &mut (*context.cast::<libc::ucontext_t>()).uc_mcontext.gregs;
        let register = |which: c_int| registers[which as usize] as usize;
        let args = [
            libc::REG_RDI,
            libc::REG_RSI,
            libc::REG_RDX,
            libc::REG_R10,
            libc::REG_R8,
            libc::REG_R9,
        ]
        .map(register);
        let errno = *libc::__errno_location();
        let result = by_number(registers[libc::REG_RAX as usize], args);
        *libc::__errno_location() = errno;
        registers[libc::REG_RAX as usize] = result as i64;
    }
}

struct Thread {
    start: Start,
    argument: *mut c_void,
}

extern "C" fn begin(thread: *mut c_void) -> *mut c_void {
    let Thread { start, argument } = unsafe { thread.cast::<Thread>().read() };
    unsafe { libc::free(thread) };
    dispatch();
    start(argument)
}

export! {
    fn pthread_create(
        thread: *mut libc::pthread_t, attributes: *const libc::pthread_attr_t, start: Start, argument: *mut c_void,
    ) -> c_int {
        let real: unsafe extern "C" fn(*mut libc::pthread_t, *const libc::pthread_attr_t, Start, *mut c_void) -> c_int =
            next(c"pthread_create");
        page();
        let own = libc::malloc(size_of::<Thread>()).cast::<Thread>();
        if own.is_null() {
            return libc::EAGAIN;
        }
        own.write(Thread { start, argument });
        let error = real(thread, attributes, begin, own.cast());
        if error != 0 {
            libc::free(own.cast());
        }
        error
    }
}

/// Undoes [`crate::finish`]: from a libc result back to the kernel's.
fn kernel(result: impl Into<i64>) -> isize {
    match result.into() {
        -1 => -(unsafe { *libc::__errno_location() } as isize),
        result => result as isize,
    }
}

/// Hides the kernel's clock page, so that a program that reads the clock without a system call has to make one.
unsafe fn auxiliary_vector(args: [usize; 6]) -> isize {
    let copied = unsafe { raw::call(libc::SYS_prctl, args) };
    let entries = copied.max(0) as usize / size_of::<[libc::c_ulong; 2]>();
    for entry in
        unsafe { std::slice::from_raw_parts_mut(args[1] as *mut [libc::c_ulong; 2], entries) }
    {
        if entry[0] == libc::AT_SYSINFO_EHDR {
            entry[0] = libc::AT_IGNORE;
        }
    }
    copied
}

/// A system call with the shim's meaning where the libc function of that name has one.
pub unsafe fn by_number(number: c_long, args: [usize; 6]) -> isize {
    let [a, b, c, d, e, f] = args;
    let at = libc::AT_FDCWD;
    unsafe {
        match number {
            libc::SYS_futex => wait::futex(args),
            libc::SYS_clock_gettime => kernel(time::clock_gettime(a as i32, b as _)),
            libc::SYS_gettimeofday => kernel(time::gettimeofday(a as _, b as _)),
            libc::SYS_time => time::time(a as _) as isize,
            libc::SYS_clock_nanosleep => {
                -(wait::clock_nanosleep(a as i32, b as i32, c as _, d as _) as isize)
            }
            libc::SYS_nanosleep => kernel(wait::nanosleep(a as _, b as _)),
            libc::SYS_epoll_wait => kernel(wait::epoll_wait(a as i32, b as _, c as i32, d as i32)),
            libc::SYS_epoll_pwait => kernel(wait::epoll_pwait(
                a as i32, b as _, c as i32, d as i32, e as _,
            )),
            libc::SYS_epoll_pwait2 => kernel(wait::epoll_pwait2(
                a as i32, b as _, c as i32, d as _, e as _,
            )),
            libc::SYS_poll => kernel(wait::poll(a as _, b as _, c as i32)),
            libc::SYS_ppoll => kernel(wait::ppoll(a as _, b as _, c as _, d as _)),
            libc::SYS_select => kernel(wait::select(a as i32, b as _, c as _, d as _, e as _)),
            libc::SYS_getrandom => {
                random::fill(a as _, b);
                b as isize
            }
            libc::SYS_sched_getaffinity => {
                kernel(process::sched_getaffinity(a as i32, b, c as _));
                (page().cpus.load(Relaxed) as usize).div_ceil(64).min(b / 8) as isize * 8
            }

            libc::SYS_open => files::open_at(at, a as _, b as i32, c as u32),
            libc::SYS_openat => files::open_at(a as i32, b as _, c as i32, d as u32),
            libc::SYS_write => kernel(files::write(a as i32, b as _, c) as i64),
            libc::SYS_pwrite64 => kernel(files::pwrite(a as i32, b as _, c, d as i64) as i64),
            libc::SYS_writev => kernel(files::writev(a as i32, b as _, c as i32) as i64),
            libc::SYS_pwritev => {
                kernel(files::pwritev(a as i32, b as _, c as i32, d as i64) as i64)
            }
            libc::SYS_copy_file_range => {
                files::copy_range(a as i32, b as _, c as i32, d as _, e, f as u32)
            }
            libc::SYS_sendfile => kernel(files::sendfile(a as i32, b as i32, c as _, d) as i64),
            libc::SYS_fsync => kernel(files::fsync(a as i32)),
            libc::SYS_fdatasync => kernel(files::fdatasync(a as i32)),
            libc::SYS_sync => {
                files::sync();
                0
            }
            libc::SYS_syncfs => kernel(files::syncfs(a as i32)),
            libc::SYS_rename => files::rename_at(at, a as _, at, b as _, 0),
            libc::SYS_renameat => files::rename_at(a as i32, b as _, c as i32, d as _, 0),
            libc::SYS_renameat2 => files::rename_at(a as i32, b as _, c as i32, d as _, e as u32),
            libc::SYS_unlink => files::unlink_at(at, a as _, 0),
            libc::SYS_rmdir => files::unlink_at(at, a as _, libc::AT_REMOVEDIR),
            libc::SYS_unlinkat => files::unlink_at(a as i32, b as _, c as i32),
            libc::SYS_ftruncate => kernel(files::ftruncate(a as i32, b as i64)),
            libc::SYS_truncate => kernel(files::truncate(a as _, b as i64)),
            libc::SYS_fallocate => kernel(files::fallocate(a as i32, b as i32, c as i64, d as i64)),
            libc::SYS_mkdir => kernel(files::mkdir(a as _, b as u32)),
            libc::SYS_mkdirat => kernel(files::mkdirat(a as i32, b as _, c as u32)),
            libc::SYS_link => kernel(files::link(a as _, b as _)),
            libc::SYS_linkat => kernel(files::linkat(a as i32, b as _, c as i32, d as _, e as i32)),
            libc::SYS_symlink => kernel(files::symlink(a as _, b as _)),
            libc::SYS_symlinkat => kernel(files::symlinkat(a as _, b as i32, c as _)),
            libc::SYS_chmod => kernel(files::chmod(a as _, b as u32)),
            libc::SYS_fchmod => kernel(files::fchmod(a as i32, b as u32)),
            libc::SYS_utimensat => kernel(files::utimensat(a as i32, b as _, c as _, d as i32)),
            libc::SYS_mmap => {
                kernel(files::mmap(a as _, b, c as i32, d as i32, e as i32, f as i64) as i64)
            }

            libc::SYS_read => kernel(sockets::read(a as i32, b as _, c) as i64),
            libc::SYS_readv => kernel(sockets::readv(a as i32, b as _, c as i32) as i64),
            libc::SYS_recvfrom => {
                kernel(sockets::recvfrom(a as i32, b as _, c, d as i32, e as _, f as _) as i64)
            }
            libc::SYS_recvmsg => kernel(sockets::recvmsg(a as i32, b as _, c as i32) as i64),
            libc::SYS_accept => kernel(sockets::accept(a as i32, b as _, c as _)),
            libc::SYS_accept4 => kernel(sockets::accept4(a as i32, b as _, c as _, d as i32)),
            libc::SYS_sendto => {
                kernel(sockets::sendto(a as i32, b as _, c, d as i32, e as _, f as u32) as i64)
            }
            libc::SYS_sendmsg => kernel(sockets::sendmsg(a as i32, b as _, c as i32) as i64),
            libc::SYS_setsockopt => kernel(sockets::setsockopt(
                a as i32, b as i32, c as i32, d as _, e as u32,
            )),
            libc::SYS_getsockopt => kernel(sockets::getsockopt(
                a as i32, b as i32, c as i32, d as _, e as _,
            )),
            libc::SYS_kill => kernel(process::kill(a as i32, b as i32)),
            libc::SYS_timerfd_create => kernel(process::timerfd_create(a as i32, b as i32)),

            libc::SYS_io_uring_setup | libc::SYS_futex_waitv => {
                unmodelled("a wait by io_uring or futex_waitv");
                -(libc::ENOSYS as isize)
            }
            libc::SYS_prctl if a == PR_GET_AUXV => auxiliary_vector(args),
            _ => raw::call(number, args),
        }
    }
}
