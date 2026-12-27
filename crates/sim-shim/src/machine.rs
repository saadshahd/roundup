//! What a program reads about the machine: random bytes, load, memory, mounts and time since the start.

use crate::{page, path, random};
use sim_page::{Clock, sys};
use std::io::Write;

/// Opens what stands for this file in the world; `None` for a file that the kernel answers for.
pub fn open(name: &[u8]) -> Option<isize> {
    match name {
        b"/dev/urandom" | b"/dev/random" => {
            let fd = open_beside(b"/../urandom");
            if fd >= 0 {
                unsafe { sys!(SYS_lseek, fd, random::next() % (1 << 20), libc::SEEK_SET) };
            }
            Some(fd)
        }
        b"/proc/loadavg" => Some(open_beside(b"/../machine/loadavg")),
        b"/proc/meminfo" => Some(open_beside(b"/../machine/meminfo")),
        b"/proc/self/cgroup" => Some(made(|text| writeln!(text, "0::/"))),
        b"/proc/mounts" | b"/proc/self/mounts" => {
            Some(made(|text| writeln!(text, "tmpfs / tmpfs rw 0 0")))
        }
        b"/proc/self/mountinfo" => Some(made(|text| {
            writeln!(text, "1 0 0:1 / / rw - tmpfs tmpfs rw")
        })),
        b"/proc/uptime" => Some(made(|text| {
            let up = page().now(Clock::Boot) / 10_000_000;
            let idle = up * u64::from(cpus());
            writeln!(
                text,
                "{}.{:02} {}.{:02}",
                up / 100,
                up % 100,
                idle / 100,
                idle % 100
            )
        })),
        b"/proc/stat" => Some(made(|text| {
            let up = page().now(Clock::Boot) / 10_000_000;
            let all = up * u64::from(cpus());
            writeln!(text, "cpu  0 0 0 {all} 0 0 0 0 0 0")?;
            for cpu in 0..cpus() {
                writeln!(text, "cpu{cpu} 0 0 0 {up} 0 0 0 0 0 0")?;
            }
            let began = page().began.load(std::sync::atomic::Ordering::Relaxed);
            writeln!(text, "btime {began}")
        })),
        _ => None,
    }
}

fn cpus() -> u32 {
    page().cpus.load(std::sync::atomic::Ordering::Relaxed)
}

fn open_beside(name: &[u8]) -> isize {
    let mut file = path::root(page());
    file.push(name);
    let flags = libc::O_RDONLY | libc::O_CLOEXEC;
    unsafe { sys!(SYS_openat, libc::AT_FDCWD, file.pointer(), flags, 0) }
}

/// A file that holds this text and is read from its start.
fn made(text: impl FnOnce(&mut &mut [u8]) -> std::io::Result<()>) -> isize {
    let mut buffer = [0; 4096];
    let mut rest = &mut buffer[..];
    if text(&mut rest).is_err() {
        crate::die("too many CPUs for /proc/stat");
    }
    let len = 4096 - rest.len();
    unsafe {
        let fd = sys!(SYS_memfd_create, c"proc".as_ptr(), libc::MFD_CLOEXEC);
        if fd >= 0 {
            sys!(SYS_pwrite64, fd, buffer.as_ptr(), len, 0);
        }
        fd
    }
}
