//! MC20, MC21: the Spool, one fsynced file per hook report in a queue directory of its own per Daemon
//! (`<root>/queue/<key>`), written by `rup` and read by whoever applies it: the Daemon's drain on this
//! machine, or the relay for a Mac. SP8684b, SP8684c: a Daemon lists only its own queue, and an item's
//! removal is one unlink, so no cost grows with what other Daemons owe or what the store holds.

use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::{FileTypeExt, OpenOptionsExt};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rustix::fs::{FlockOperation, flock};
use tokio::net::unix::pipe::{Receiver, Sender};

/// `$RUPQ_DIR`, else `~/.rupq`.
pub fn root() -> io::Result<PathBuf> {
    if let Some(dir) = std::env::var_os("RUPQ_DIR") {
        return Ok(dir.into());
    }
    std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join(".rupq"))
        .ok_or_else(|| io::Error::other("neither RUPQ_DIR nor HOME is set"))
}

/// SP8684a: the largest item a queue accepts, in bytes. `rup signal` cuts a payload far below it;
/// the cap refuses what no caller meant to send.
pub const ITEM_MAX: usize = 4 << 20;

/// The queue of the machine's Agents: a machine has no Daemon, and its relay serves one queue.
pub fn machine_queue(root: &Path) -> PathBuf {
    root.join("queue").join("machine")
}

/// SP8684c: the queue of the Daemon at `socket`, so each Project and App has its own.
pub fn queue(root: &Path, socket: &Path) -> PathBuf {
    let hash = socket
        .as_os_str()
        .as_encoded_bytes()
        .iter()
        .fold(0xcbf2_9ce4_8422_2325_u64, |hash, byte| {
            (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3)
        });
    root.join("queue").join(format!("{hash:016x}"))
}

/// One queued item: `<agent>:<seq>` is its file name, and nothing reads its line until `line`.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    queue: Arc<Path>,
    seq: u64,
}

impl PartialEq for Entry {
    fn eq(&self, other: &Self) -> bool {
        self.id == other.id && self.queue == other.queue
    }
}

impl Entry {
    /// The Agent that sent it: `id` is `<agent>:<seq>`.
    pub fn agent(&self) -> &str {
        self.id.rsplit_once(':').map_or("", |(agent, _)| agent)
    }

    /// The report's line.
    pub fn line(&self) -> io::Result<String> {
        fs::read_to_string(self.queue.join(&self.id))
    }
}

/// The queue's lock, kept until the returned file drops.
pub fn locked(queue: &Path) -> io::Result<fs::File> {
    fs::create_dir_all(queue)?;
    let lock = OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(queue.join("spool.lock"))?;
    lock_within(&lock)?;
    Ok(lock)
}

pub fn lock_within(file: &fs::File) -> io::Result<()> {
    let waiter = file.try_clone()?;
    let (sent, answer) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("spool-lock".into())
        .spawn(move || {
            let _ = sent.send(flock(&waiter, FlockOperation::LockExclusive));
        })?;
    match answer.recv_timeout(LOCK_BOUND) {
        Ok(locked) => locked.map_err(io::Error::from),
        Err(_) => Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "the Spool is locked",
        )),
    }
}

const LOCK_BOUND: std::time::Duration = std::time::Duration::from_millis(700);

/// Queue `line` as item `id` and ring the queue's Doorbell; durable once this returns.
pub fn append(queue: &Path, id: &str, line: &str) -> io::Result<()> {
    if line.len() > ITEM_MAX {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            format!(
                "the report is {} bytes; a Spool item holds {ITEM_MAX}",
                line.len()
            ),
        ));
    }
    fs::create_dir_all(queue)?;
    let temp = queue.join(format!(".{id}"));
    let mut file = fs::File::create(&temp)?;
    file.write_all(line.as_bytes())?;
    let item = queue.join(id);
    fs::rename(&temp, &item)?;
    ring(queue);
    let Err(unsynced) = file
        .sync_data()
        .and_then(|()| fs::File::open(queue)?.sync_all())
    else {
        return Ok(());
    };
    match fs::remove_file(&item) {
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        _ => Err(unsynced),
    }
}

const DOORBELL: &str = ".doorbell";

fn ring(queue: &Path) {
    let bell = OpenOptions::new()
        .write(true)
        .custom_flags(rustix::fs::OFlags::NONBLOCK.bits().cast_signed())
        .open(queue.join(DOORBELL));
    if let Ok(mut bell) = bell
        && bell.metadata().is_ok_and(|it| it.file_type().is_fifo())
    {
        let _ = bell.write(b"!");
    }
}

pub struct Doorbell {
    receiver: Receiver,
    _keeps_it_open: Sender,
}

impl Doorbell {
    pub fn hang(queue: &Path) -> io::Result<Self> {
        fs::create_dir_all(queue)?;
        let path = queue.join(DOORBELL);
        match nix::unistd::mkfifo(&path, nix::sys::stat::Mode::S_IRWXU) {
            Ok(()) | Err(nix::errno::Errno::EEXIST) => {}
            Err(err) => return Err(err.into()),
        }
        Ok(Self {
            receiver: tokio::net::unix::pipe::OpenOptions::new().open_receiver(&path)?,
            _keeps_it_open: tokio::net::unix::pipe::OpenOptions::new().open_sender(&path)?,
        })
    }

    pub async fn rung(&self) {
        if self.receiver.readable().await.is_err() {
            return std::future::pending().await;
        }
        let mut rings = [0; 512];
        while self
            .receiver
            .try_read(&mut rings)
            .is_ok_and(|read| read > 0)
        {}
    }
}

/// The queue's items by Agent and `seq`: names only, no item is opened.
pub fn pending(queue: &Path) -> io::Result<Vec<Entry>> {
    pending_of(queue, |_| true)
}

pub fn pending_of(queue: &Path, mut wanted: impl FnMut(&str) -> bool) -> io::Result<Vec<Entry>> {
    let folder: Arc<Path> = Arc::from(queue);
    let names = match fs::read_dir(queue) {
        Ok(names) => names,
        Err(err) if err.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(err) => return Err(err),
    };
    let mut items: Vec<Entry> = names
        .filter_map(Result::ok)
        .filter_map(|item| {
            let id = item.file_name().into_string().ok()?;
            let (agent, seq) = id.rsplit_once(':')?;
            let seq = seq.parse().unwrap_or(0);
            (!id.starts_with('.') && wanted(agent)).then(|| Entry {
                seq,
                queue: Arc::clone(&folder),
                id,
            })
        })
        .collect();
    items.sort_unstable_by(|a, b| (a.agent(), a.seq).cmp(&(b.agent(), b.seq)));
    Ok(items)
}

/// MC23: delete item `id`, once whoever applies it has acked.
pub fn remove(queue: &Path, id: &str) -> io::Result<()> {
    release(queue, id)?;
    match fs::remove_file(queue.join(id)) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(err) => Err(err),
    }
}

pub const SET_ASIDE: &str = "set-aside";

const DEATHS: u32 = 2;

fn hand_mark(queue: &Path, id: &str) -> PathBuf {
    queue.join(format!(".hand.{id}"))
}

#[derive(Debug, PartialEq, Eq)]
pub enum Hand {
    Marked,
    SetAside,
}

pub fn hold(queue: &Path, id: &str) -> io::Result<Hand> {
    let mark = hand_mark(queue, id);
    let deaths: u32 = match fs::read_to_string(&mark) {
        Ok(text) => text.trim().parse().unwrap_or(1),
        Err(err) if err.kind() == io::ErrorKind::NotFound => 0,
        Err(err) => return Err(err),
    };
    if deaths >= DEATHS {
        let folder = queue.join(SET_ASIDE);
        fs::create_dir_all(&folder)?;
        fs::rename(queue.join(id), folder.join(id))?;
        fs::remove_file(&mark)?;
        fs::File::open(queue)?.sync_all()?;
        return Ok(Hand::SetAside);
    }
    fs::write(&mark, (deaths + 1).to_string())?;
    Ok(Hand::Marked)
}

pub fn release(queue: &Path, id: &str) -> io::Result<()> {
    match fs::remove_file(hand_mark(queue, id)) {
        Err(err) if err.kind() != io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// OC8711i: a Spool folder untouched for this long belongs to a Daemon that never came back.
pub const EXPIRY: std::time::Duration = std::time::Duration::from_secs(30 * 24 * 60 * 60);

/// OC8711i: mark `own` seen when it exists, then remove each other Daemon's queue not written for `window`. One
/// listing of the queue root; no item is opened.
pub fn expire(root: &Path, own: &Path, window: std::time::Duration) -> io::Result<usize> {
    let now = std::time::SystemTime::now();
    if let Ok(folder) = fs::File::open(own) {
        folder.set_modified(now)?;
    }
    let Some(cutoff) = now.checked_sub(window) else {
        return Ok(0);
    };
    let mut removed = 0;
    for folder in fs::read_dir(root.join("queue"))?.filter_map(Result::ok) {
        let path = folder.path();
        if path == own || folder.file_name() == "machine" {
            continue;
        }
        let stale = folder
            .metadata()
            .and_then(|meta| meta.modified())
            .is_ok_and(|written| written < cutoff);
        if stale && discard(&path) {
            removed += 1;
        }
    }
    Ok(removed)
}

fn discard(folder: &Path) -> bool {
    if !folder.join(SET_ASIDE).is_dir() {
        return fs::remove_dir_all(folder).is_ok();
    }
    let Ok(names) = fs::read_dir(folder) else {
        return false;
    };
    names
        .filter_map(Result::ok)
        .filter(|entry| entry.file_name() != SET_ASIDE)
        .all(|entry| fs::remove_file(entry.path()).is_ok())
}
