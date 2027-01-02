use std::collections::BTreeSet;
use std::fs::{self, File};
use std::os::fd::AsRawFd;
use std::path::Path;
use std::sync::Mutex;

static LOCKED: Mutex<BTreeSet<(String, usize, usize)>> = Mutex::new(BTreeSet::new());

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
        lock_part(&file, offset, length);
    }
}

pub(crate) fn lock_file(path: &Path) {
    let Ok(file) = File::open(path) else { return };
    let Ok(about) = file.metadata() else { return };
    let mut locked = LOCKED.lock().expect("one thread runs the world");
    let length = about.len() as usize;
    if locked.insert((path.display().to_string(), 0, length)) {
        lock_part(&file, 0, length);
    }
}

fn lock_part(file: &File, offset: usize, length: usize) {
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

fn read(path: &str) -> u64 {
    let text = fs::read_to_string(path).unwrap_or_default();
    let count = text
        .lines()
        .find_map(|line| line.strip_prefix("read_bytes: "));
    count.and_then(|count| count.parse().ok()).unwrap_or(0)
}

pub(crate) fn disk_reads(pids: &[i32]) -> u64 {
    let running: u64 = pids
        .iter()
        .map(|pid| read(&format!("/proc/{pid}/io")))
        .sum();
    (running + read("/proc/self/io")).saturating_sub(read("/proc/thread-self/io"))
}
