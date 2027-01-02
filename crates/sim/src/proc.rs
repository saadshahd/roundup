use crate::isolate::{PROGRAM_PRIORITY, real_time};
use std::ffi::OsStr;
use std::fmt::Write as _;
use std::fs;
use std::io;
use std::os::unix::process::CommandExt;
use std::path::PathBuf;
use std::process::{ChildStderr, ChildStdin, ChildStdout, Command};

#[derive(Debug)]
pub struct Running {
    pub pid: i32,
    pub stdin: Option<ChildStdin>,
    pub stdout: Option<ChildStdout>,
    pub stderr: Option<ChildStderr>,
}

const SPIN_LIMIT: u64 = 20_000_000;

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
            let no_dump = libc::rlimit {
                rlim_cur: 1,
                rlim_max: 1,
            };
            libc::setrlimit(libc::RLIMIT_CORE, &raw const no_dump);
            real_time(PROGRAM_PRIORITY)
        });
    }
}

pub(crate) fn start(command: &mut Command) -> io::Result<Running> {
    let mut child = command.spawn()?;
    Ok(Running {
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

pub(crate) fn pids() -> Vec<i32> {
    let mut pids = numbers("/proc");
    pids.retain(|pid| *pid != 1);
    pids
}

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

pub(crate) fn any_busy() -> bool {
    pids().into_iter().any(|pid| {
        numbers(&format!("/proc/{pid}/task"))
            .into_iter()
            .any(|tid| !matches!(state(pid, tid), None | Some(b'S' | b'Z' | b'X' | b'T')))
    })
}

pub(crate) fn runnable() -> String {
    let mut text = String::new();
    for pid in pids() {
        for tid in numbers(&format!("/proc/{pid}/task")) {
            if let Some(state) = state(pid, tid).filter(|state| !b"SI".contains(state)) {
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

pub(crate) fn kill_all() {
    unsafe {
        libc::kill(-1, libc::SIGKILL);
        while libc::waitpid(-1, std::ptr::null_mut(), 0) > 0
            || *libc::__errno_location() == libc::EINTR
        {}
    }
}
