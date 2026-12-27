//! Program files that stay in memory.
//!
//! A thread that needs a page of its program from the real disk waits for the disk, and the next thread runs first. How
//! often that happens depends on what else the machine does. So the world locks what it has seen its programs map, and
//! counts what they still had to read.

use std::collections::BTreeSet;
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::sync::Mutex;

/// Device and inode, offset and length of each piece. The locks last as long as this process, over all its worlds.
static LOCKED: Mutex<BTreeSet<(String, usize, usize)>> = Mutex::new(BTreeSet::new());

/// Locks the pieces of files on a disk that `maps` (the text of `/proc/<pid>/maps`) shows.
pub(crate) fn lock(maps: &str) {
    let mut locked = LOCKED.lock().expect("one thread runs the world");
    for line in maps.lines() {
        let mut words = line.split_whitespace();
        let (Some(range), Some(rights), Some(offset), Some(device), Some(inode)) = (
            words.next(),
            words.next(),
            words.next(),
            words.next(),
            words.next(),
        ) else {
            continue;
        };
        let on_disk = !device.starts_with("00:") && rights.ends_with('p');
        let Some((path, (from, to))) = words.next().zip(range.split_once('-')) else {
            continue;
        };
        let number = |hex| usize::from_str_radix(hex, 16).unwrap_or(0);
        let (offset, length) = (number(offset), number(to) - number(from));
        if !on_disk || !locked.insert((format!("{device} {inode}"), offset, length)) {
            continue;
        }
        let Ok(file) = File::open(path) else { continue };
        unsafe {
            let at = libc::mmap(
                std::ptr::null_mut(),
                length,
                libc::PROT_READ,
                libc::MAP_SHARED,
                file.as_raw_fd(),
                offset as i64,
            );
            if at != libc::MAP_FAILED {
                libc::mlock(at, length);
            }
        }
    }
}

fn read(path: &str) -> u64 {
    let text = fs::read_to_string(path).unwrap_or_default();
    let count = text
        .lines()
        .find_map(|line| line.strip_prefix("read_bytes: "));
    count.and_then(|count| count.parse().ok()).unwrap_or(0)
}

/// The bytes that processes of the world read from a disk: those that run, and the dead, whose counts the world
/// inherits.
pub(crate) fn disk_reads(pids: &[i32]) -> u64 {
    let running: u64 = pids
        .iter()
        .map(|pid| read(&format!("/proc/{pid}/io")))
        .sum();
    (running + read("/proc/self/io")).saturating_sub(read("/proc/thread-self/io"))
}
