//! What a power loss leaves on the disk.
//!
//! The model, from the journal that the shim writes (`sim_page::journal`):
//! - `fsync` or `fdatasync` of a file makes its bytes and size durable. Syncing anything also makes every earlier
//!   change of names durable (create, rename, unlink, mkdir), as a journaling file system commits them in order.
//! - The system writes back on its own: whatever is older than [`WRITEBACK`] is durable.
//! - Names changed since the last sync survive up to some point: a prefix of them, never a later one alone.
//! - Bytes written since a file's last sync survive page by page (4096 bytes): each page holds what some moment since
//!   the sync gave it. The size does the same on its own; a page that never arrived reads as zeros.
//! - So a file that was written and renamed without a sync may come back under its new name empty or in part.
//!
//! Not in the model, and so durable at once: writes of C's `stdio`, of a static program, of the world itself, and the
//! SQLite `-shm` mapping (which SQLite rebuilds after a power loss).

use sim_page::journal::{self, Head};
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::{self, ErrorKind};
use std::os::unix::ffi::OsStrExt;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::Duration;

const PAGE: usize = 4096;
/// Linux writes data back once it is this old (`dirty_expire_centisecs`).
const WRITEBACK: Duration = Duration::from_secs(30);
const COMPACT_ABOVE: u64 = 32 << 20;

struct Record {
    head: Head,
    from: PathBuf,
    to: PathBuf,
    data: Vec<u8>,
}

impl Record {
    const fn on_bytes(&self) -> bool {
        matches!(self.head.kind, journal::WRITE | journal::TRUNCATE)
    }

    const fn on_names(&self) -> bool {
        matches!(
            self.head.kind,
            journal::CREATE | journal::RENAME | journal::UNLINK | journal::MKDIR | journal::RMDIR
        )
    }

    const fn syncs(&self, inode: u64) -> bool {
        self.head.kind == journal::SYNC_ALL
            || (self.head.kind == journal::SYNC && self.head.inode == inode)
    }
}

/// The journal at `now` ([`sim_page::Page::mono`]), with a sync where the system has written everything back.
fn read(place: &Path, now: u64) -> io::Result<Vec<Record>> {
    let bytes = fs::read(place.join("journal"))?;
    let mut rest = &bytes[..];
    let mut take = |len: usize| {
        let (part, after) = rest.split_at_checked(len)?;
        rest = after;
        Some(part)
    };
    let mut records = Vec::new();
    while let Some(head) = take(size_of::<Head>()) {
        let head = unsafe { head.as_ptr().cast::<Head>().read_unaligned() };
        let path = |bytes: &[u8]| PathBuf::from(std::ffi::OsStr::from_bytes(bytes));
        let whole = (|| {
            let (from, to) = (
                path(take(head.from as usize)?),
                path(take(head.to as usize)?),
            );
            Some(Record {
                head,
                from,
                to,
                data: take(head.data as usize)?.to_vec(),
            })
        })();
        records.push(whole.ok_or_else(|| io::Error::other("the journal ends inside a record"))?);
    }
    let written_back = now.saturating_sub(WRITEBACK.as_nanos() as u64);
    let young = records.partition_point(|record| record.head.time < written_back);
    let head = Head {
        kind: journal::SYNC_ALL,
        time: written_back,
        ..Head::default()
    };
    records.insert(
        young,
        Record {
            head,
            from: PathBuf::new(),
            to: PathBuf::new(),
            data: Vec::new(),
        },
    );
    Ok(records)
}

fn grave(place: &Path, number: u64) -> PathBuf {
    place.join("graves").join(number.to_string())
}

/// Every file under `directory`, by inode.
fn files(directory: &Path, found: &mut BTreeMap<u64, PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_dir() {
            files(&entry.path(), found)?;
        } else if kind.is_file() {
            found.insert(entry.metadata()?.ino(), entry.path());
        }
    }
    Ok(())
}

struct Draw(u64);

impl Draw {
    const fn below(&mut self, bound: usize) -> usize {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let value = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        let value = (value ^ (value >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((value ^ (value >> 31)) % bound as u64) as usize
    }
}

/// How much of what was not synced goes: a quarter of the time all of it, a quarter none.
#[derive(Clone, Copy)]
enum Loss {
    All,
    Nothing,
    Some,
}

impl Loss {
    const fn draw(draw: &mut Draw) -> Self {
        match draw.below(4) {
            0 => Self::All,
            1 => Self::Nothing,
            _ => Self::Some,
        }
    }

    /// The position in `count` changes from which on they are lost.
    const fn cut(self, draw: &mut Draw, count: usize) -> usize {
        match self {
            Self::All => 0,
            Self::Nothing => count,
            Self::Some => draw.below(count + 1),
        }
    }
}

/// Takes back a part of the unsynced effects under `root`, as `seed` says, and starts a new journal.
pub fn lose(root: &Path, now: u64, seed: u64) -> io::Result<()> {
    let place = root.parent().expect("a root inside the world's place");
    let records = read(place, now)?;
    let mut draw = Draw(seed);

    let mut inodes = BTreeMap::new();
    files(&place.join("graves"), &mut inodes)?;
    files(root, &mut inodes)?;
    for (inode, path) in &inodes {
        let last = records
            .iter()
            .rposition(|record| record.syncs(*inode))
            .map_or(0, |index| index + 1);
        let changes: Vec<&Record> = records[last..]
            .iter()
            .filter(|record| record.on_bytes() && record.head.inode == *inode)
            .collect();
        if !changes.is_empty() {
            let modified = fs::metadata(path)?.modified()?;
            fs::write(path, before(fs::read(path)?, &changes, &mut draw))?;
            File::options()
                .append(true)
                .open(path)?
                .set_modified(modified)?;
        }
    }

    let last = last_sync(&records);
    let changes: Vec<&Record> = records[last..]
        .iter()
        .filter(|record| record.on_names())
        .collect();
    let cut = Loss::draw(&mut draw).cut(&mut draw, changes.len());
    for record in changes[cut..].iter().rev() {
        match take_back(place, record) {
            Err(error) if error.kind() != ErrorKind::NotFound => return Err(error),
            _ => {}
        }
    }

    settle(root)
}

/// Makes everything under `root` durable.
pub fn settle(root: &Path) -> io::Result<()> {
    let place = root.parent().expect("a root inside the world's place");
    fs::remove_dir_all(place.join("graves"))?;
    fs::create_dir(place.join("graves"))?;
    fs::write(place.join("journal"), [])
}

fn last_sync(records: &[Record]) -> usize {
    records
        .iter()
        .rposition(|record| record.syncs(record.head.inode))
        .map_or(0, |index| index + 1)
}

/// The bytes of a file after a power loss, from its bytes now and its unsynced changes.
fn before(now: Vec<u8>, changes: &[&Record], draw: &mut Draw) -> Vec<u8> {
    let loss = Loss::draw(draw);
    let size_cut = loss.cut(draw, changes.len());
    let size = changes
        .get(size_cut)
        .map_or(now.len(), |record| record.head.size as usize);
    let ends = changes
        .iter()
        .map(|record| record.head.size.max(record.head.offset + record.head.len) as usize);
    let room = ends.max().unwrap_or(0).max(now.len());
    let cuts: Vec<usize> = (0..room.div_ceil(PAGE))
        .map(|_| loss.cut(draw, changes.len()))
        .collect();

    let mut bytes = now;
    bytes.resize(room, 0);
    for (index, record) in changes.iter().enumerate().rev() {
        let start = record.head.offset as usize;
        let truncation = record.head.kind == journal::TRUNCATE;
        let end = if truncation {
            record.head.size
        } else {
            record.head.offset + record.head.len
        } as usize;
        let mut at = start;
        while at < end {
            let next = end.min((at / PAGE + 1) * PAGE);
            let cut = if truncation {
                size_cut
            } else {
                cuts[at / PAGE]
            };
            if index >= cut {
                for (byte, place) in bytes[at..next].iter_mut().zip(at - start..) {
                    *byte = record.data.get(place).copied().unwrap_or(0);
                }
            }
            at = next;
        }
    }
    bytes.resize(size, 0);
    bytes
}

fn take_back(place: &Path, record: &Record) -> io::Result<()> {
    match record.head.kind {
        journal::CREATE => fs::remove_file(&record.from),
        journal::MKDIR => fs::remove_dir_all(&record.from),
        journal::RMDIR => fs::create_dir(&record.from),
        journal::UNLINK => fs::rename(grave(place, record.head.grave), &record.from),
        _ => {
            fs::rename(&record.to, &record.from)?;
            if record.head.grave == 0 {
                Ok(())
            } else {
                fs::rename(grave(place, record.head.grave), &record.to)
            }
        }
    }
}

/// Drops from a long journal what a sync has made durable.
pub fn compact(root: &Path, now: u64) -> io::Result<()> {
    let place = root.parent().expect("a root inside the world's place");
    let path = place.join("journal");
    if fs::metadata(&path)?.len() < COMPACT_ABOVE {
        return Ok(());
    }
    let records = read(place, now)?;
    let last = last_sync(&records);
    let mut synced = BTreeMap::new();
    for (index, record) in records
        .iter()
        .enumerate()
        .filter(|(_, record)| record.syncs(record.head.inode))
    {
        synced.insert((record.head.kind, record.head.inode), index);
    }
    let all = synced.get(&(journal::SYNC_ALL, 0)).copied();
    let mut kept = Vec::new();
    for (index, record) in records.iter().enumerate() {
        let durable = if record.on_bytes() {
            let own = synced.get(&(journal::SYNC, record.head.inode)).copied();
            own.max(all).is_some_and(|sync| index < sync)
        } else {
            index + 1 < last
        };
        if durable {
            if record.head.grave != 0 {
                fs::remove_file(grave(place, record.head.grave))?;
            }
            continue;
        }
        let head = &raw const record.head;
        kept.extend_from_slice(unsafe {
            std::slice::from_raw_parts(head.cast::<u8>(), size_of::<Head>())
        });
        kept.extend_from_slice(record.from.as_os_str().as_bytes());
        kept.extend_from_slice(record.to.as_os_str().as_bytes());
        kept.extend_from_slice(&record.data);
    }
    fs::write(path, kept)
}
