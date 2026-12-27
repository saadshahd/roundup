//! The processes of the world.

use crate::isolate::{PROCESS_PRIORITY, real_time};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command};

/// A process that the world started. Its end comes as [`crate::Event::Exit`].
#[derive(Debug)]
pub struct Process {
    pub pid: i32,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

/// Microseconds that a thread may run without blocking. Nothing else would get the CPU back from it, not even a kill of
/// the world; past this the kernel sends `SIGXCPU`, which the shim reports.
const SPIN_LIMIT: u64 = 20_000_000;

/// Makes `command` start as a process of the world: real-time priority, fixed addresses and limits.
pub(crate) fn prepare(command: &mut Command) {
    unsafe {
        command.pre_exec(|| {
            libc::personality(libc::ADDR_NO_RANDOMIZE as libc::c_ulong);
            let limit = libc::rlimit {
                rlim_cur: SPIN_LIMIT,
                rlim_max: SPIN_LIMIT + 5_000_000,
            };
            libc::setrlimit(libc::RLIMIT_RTTIME, &raw const limit);
            let limit = libc::rlimit {
                rlim_cur: 1024,
                rlim_max: 65536,
            };
            libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit);
            real_time(PROCESS_PRIORITY)
        });
    }
}

pub(crate) fn start(command: &mut Command) -> io::Result<Process> {
    let mut child = command.spawn()?;
    Ok(Process {
        pid: child.id() as i32,
        stdin: child.stdin.take(),
        stdout: child.stdout.take(),
        stderr: child.stderr.take(),
    })
}

pub(crate) fn numbers(path: &str) -> Vec<i32> {
    let mut found: Vec<i32> = fs::read_dir(path)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|entry| entry.file_name().to_str()?.parse().ok())
        .collect();
    found.sort_unstable();
    found
}

/// Every process but the world itself.
pub(crate) fn pids() -> Vec<i32> {
    let mut pids = numbers("/proc");
    pids.retain(|pid| *pid != 1);
    pids
}

/// The kernel's one-letter state of a thread; `None` when it is gone.
pub(crate) fn state(pid: i32, tid: i32) -> Option<u8> {
    let stat = fs::read(format!("/proc/{pid}/task/{tid}/stat")).ok()?;
    let name_end = stat.iter().rposition(|byte| *byte == b')')?;
    stat.get(name_end + 2).copied()
}

pub(crate) fn thread_name(pid: i32, tid: i32) -> String {
    let read = |path: String| {
        fs::read_to_string(path)
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let program = fs::read_link(format!("/proc/{pid}/exe")).unwrap_or_else(|_| PathBuf::from("?"));
    let program = program
        .file_name()
        .unwrap_or(OsStr::new("?"))
        .to_string_lossy()
        .into_owned();
    format!("{program}/{}", read(format!("/proc/{pid}/task/{tid}/comm")))
}

/// Whether any thread of any process can run or waits for the kernel rather than for an event.
pub(crate) fn any_busy() -> bool {
    pids().into_iter().any(|pid| {
        numbers(&format!("/proc/{pid}/task"))
            .into_iter()
            .any(|tid| !matches!(state(pid, tid), None | Some(b'S' | b'Z' | b'X' | b'T')))
    })
}

/// The threads that are not asleep, one per line.
pub(crate) fn runnable() -> String {
    let mut text = String::new();
    for pid in pids() {
        for tid in numbers(&format!("/proc/{pid}/task")) {
            if let Some(state) = state(pid, tid).filter(|state| *state != b'S') {
                let _ = writeln!(
                    text,
                    "  {} {pid}/{tid} {}",
                    thread_name(pid, tid),
                    state as char
                );
            }
        }
    }
    text
}

/// Kills every process of the world and takes its remains away.
pub(crate) fn kill_all() {
    unsafe {
        libc::kill(-1, libc::SIGKILL);
        while libc::waitpid(-1, std::ptr::null_mut(), 0) > 0
            || *libc::__errno_location() == libc::EINTR
        {}
    }
}
