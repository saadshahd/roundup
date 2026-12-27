//! What a power loss needs to know: before an effect on a file, what it takes away.
//!
//! The world reads this journal after a power loss and takes back effects that no `fsync` made durable
//! (`sim::power`). Only effects inside the world's root are written down.

use crate::path::{self, Path};
use crate::{ROOT_DEVICE, page};
use sim_page::journal::{self as record, Head};
use sim_page::{raw::CWD, sys};
use std::sync::atomic::Ordering::{Relaxed, SeqCst};

pub fn on() -> bool {
    page().journal.load(Relaxed) != 0
}

fn beside_root(name: &[u8]) -> Path {
    let mut path = path::root(page());
    path.push(name);
    path
}

struct Journal(isize);

impl Journal {
    fn open() -> Self {
        let path = beside_root(b"/../journal");
        let flags = libc::O_WRONLY | libc::O_APPEND | libc::O_CLOEXEC;
        let fd = unsafe { sys!(SYS_openat, CWD, path.pointer(), flags, 0) };
        if fd < 0 {
            crate::die("cannot open the world's journal");
        }
        Self(fd)
    }

    fn write(&self, bytes: &[u8]) {
        if unsafe { sys!(SYS_write, self.0, bytes.as_ptr(), bytes.len()) } != bytes.len() as isize {
            crate::die("cannot write the world's journal");
        }
    }

    fn put(&self, head: Head, from: &[u8], to: &[u8]) {
        let head = Head {
            from: from.len() as u32,
            to: to.len() as u32,
            time: page().mono.load(SeqCst),
            ..head
        };
        self.write(unsafe {
            std::slice::from_raw_parts((&raw const head).cast(), size_of::<Head>())
        });
        self.write(from);
        self.write(to);
    }
}

impl Drop for Journal {
    fn drop(&mut self) {
        unsafe { sys!(SYS_close, self.0) };
    }
}

fn ours(fd: i32) -> Option<libc::stat> {
    path::stat_fd(fd).filter(|stat| stat.st_dev == ROOT_DEVICE.load(Relaxed))
}

/// The bytes of `fd` from `offset` to `end`, copied behind a record of `kind`.
fn overwritten(fd: i32, kind: u32, stat: &libc::stat, offset: u64, len: u64) {
    let size = stat.st_size as u64;
    let end = if kind == record::TRUNCATE {
        size
    } else {
        size.min(offset + len)
    };
    let data = end.saturating_sub(offset);
    let journal = Journal::open();
    journal.put(
        Head {
            kind,
            inode: stat.st_ino,
            offset,
            len,
            size,
            data,
            ..Head::default()
        },
        &[],
        &[],
    );
    if data == 0 {
        return;
    }
    let source = path::reopen(fd);
    if source < 0 {
        crate::die("cannot read a file that is about to change");
    }
    let mut buffer = [0u8; 1 << 14];
    let mut at = offset;
    while at < end {
        let want = buffer.len().min((end - at) as usize);
        let read = unsafe { sys!(SYS_pread64, source, buffer.as_mut_ptr(), want, at) };
        if read <= 0 {
            crate::die("a file shrank while its old bytes were read");
        }
        journal.write(&buffer[..read as usize]);
        at += read as u64;
    }
    unsafe { sys!(SYS_close, source) };
}

/// A write of `len` bytes at `offset`; without an offset, where the file's own position is.
pub fn write(fd: i32, offset: Option<u64>, len: u64) {
    let Some(stat) = on().then(|| ours(fd)).flatten() else {
        return;
    };
    let offset = offset.unwrap_or_else(|| unsafe {
        if sys!(SYS_fcntl, fd, libc::F_GETFL) as i32 & libc::O_APPEND != 0 {
            stat.st_size as u64
        } else {
            sys!(SYS_lseek, fd, 0, libc::SEEK_CUR).max(0) as u64
        }
    });
    overwritten(fd, record::WRITE, &stat, offset, len);
}

pub fn truncate(fd: i32, size: u64) {
    let Some(stat) = on().then(|| ours(fd)).flatten() else {
        return;
    };
    overwritten(fd, record::TRUNCATE, &stat, size, 0);
}

pub fn synced(fd: i32) {
    if let Some(stat) = on().then(|| ours(fd)).flatten() {
        Journal::open().put(
            Head {
                kind: record::SYNC,
                inode: stat.st_ino,
                ..Head::default()
            },
            &[],
            &[],
        );
    }
}

pub fn synced_all() {
    if on() {
        Journal::open().put(
            Head {
                kind: record::SYNC_ALL,
                ..Head::default()
            },
            &[],
            &[],
        );
    }
}

fn watched(path: &Path) -> bool {
    on() && path.inside(path::root(page()).bytes())
}

/// A name that now exists: a file, a link or a directory (`kind`).
pub fn appeared(kind: u32, path: &Path) {
    if watched(path) {
        Journal::open().put(
            Head {
                kind,
                ..Head::default()
            },
            path.bytes(),
            &[],
        );
    }
}

/// Keeps the file at `path` alive under a second name, and returns that name's number.
pub fn bury(path: &Path) -> u64 {
    let there = watched(path)
        && path::stat(path).is_some_and(|stat| stat.st_mode & libc::S_IFMT != libc::S_IFDIR);
    if !there {
        return 0;
    }
    let grave = page().graves.fetch_add(1, SeqCst) + 1;
    let mut link = beside_root(b"/../graves/");
    link.push_number(grave);
    if unsafe { sys!(SYS_linkat, CWD, path.pointer(), CWD, link.pointer(), 0) } != 0 {
        crate::die("cannot keep a file that is about to go");
    }
    grave
}

pub fn went(path: &Path, grave: u64) {
    if watched(path) {
        let kind = if grave == 0 {
            record::RMDIR
        } else {
            record::UNLINK
        };
        Journal::open().put(
            Head {
                kind,
                grave,
                ..Head::default()
            },
            path.bytes(),
            &[],
        );
    }
}

pub fn renamed(from: &Path, to: &Path, grave: u64) {
    if watched(from) || watched(to) {
        Journal::open().put(
            Head {
                kind: record::RENAME,
                grave,
                ..Head::default()
            },
            from.bytes(),
            to.bytes(),
        );
    }
}
