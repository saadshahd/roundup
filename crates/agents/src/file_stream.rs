//! FE8927: one file-event stream for the Daemon. Owners register a path prefix and get a handle;
//! the stream's single watcher feeds a table that routes each change to the owner of the longest
//! matching prefix, after dropping build noise.
use std::collections::{BTreeMap, BTreeSet};
use std::io;
use std::path::{Component, Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock, RwLock, Weak};

/// How many routed events pass between writes of the last event id.
const PERSIST_EVERY: u64 = 64;

/// One change, as an owner sees it. `rescan` says the stream lost track below `path`.
pub struct Change {
    pub path: PathBuf,
    pub rescan: bool,
}

/// What a prefix covers.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    /// The prefix and everything below it.
    Tree,
    /// The prefix and its direct children.
    Folder,
    /// The prefix alone, a file that may not exist yet.
    File,
}

/// One event from the backend; `id` is the OS event id when it has one.
pub struct Raw {
    pub path: PathBuf,
    pub rescan: bool,
    pub id: Option<u64>,
}

pub type Sink = Arc<dyn Fn(Raw) + Send + Sync>;

/// The seam to the OS: one per stream, so one watcher per Daemon.
pub trait Backend: Send + Sync {
    /// Starts sending to `sink`, replaying from `since` when the OS can. Returns whether it
    /// resumed from `since`; `false` means it started from now. It crawls nothing either way.
    fn start(&self, since: Option<u64>, sink: Sink) -> bool;
    fn watch(&self, path: &Path, recursive: bool) -> io::Result<()>;
    fn unwatch(&self, path: &Path);
}

type Deliver = Arc<dyn Fn(&Change) + Send + Sync>;

struct Owner {
    scope: Scope,
    deliver: Deliver,
}

#[derive(Default)]
struct Table {
    owners: BTreeMap<PathBuf, Vec<(u64, Owner)>>,
    active: BTreeSet<(PathBuf, bool)>,
    /// Roots that do not exist yet, each watched through its nearest existing parent.
    waiting: BTreeMap<PathBuf, PathBuf>,
    /// Backend calls planned under this lock, applied in order after it is released.
    pending: Vec<Op>,
}

enum Op {
    Watch(PathBuf, bool),
    Unwatch(PathBuf),
}

/// Work for the thread that applies backend calls, so no caller waits on the OS.
enum Job {
    /// A registration whose watch is planned: apply it, then tell its owner to rescan.
    Arm {
        prefix: PathBuf,
        serial: u64,
        deliver: Deliver,
    },
    /// Planned calls to apply, and roots that now exist whose owners must read them once.
    Apply(Vec<(Deliver, PathBuf)>),
}

struct Inner {
    backend: Box<dyn Backend>,
    /// Hands each registration to the one thread that arms watches (see `Stream::register`).
    arming: Sender<Job>,
    table: Mutex<Table>,
    /// Serialises backend calls. The OS watcher answers a watch or unwatch from its event thread,
    /// which is also the thread that routes events, so no backend call may run under `table`.
    applying: Mutex<()>,
    store: Option<PathBuf>,
    serial: AtomicU64,
    last: AtomicU64,
    routed: AtomicU64,
}

pub struct Stream(Arc<Inner>);

/// Keeps a prefix registered; dropping it removes the prefix and its watch.
pub struct Handle {
    inner: Arc<Inner>,
    prefix: PathBuf,
    serial: u64,
}

impl Stream {
    /// Starts the stream on `backend`, resuming from the id stored in `store` when there is one.
    pub fn new(backend: Box<dyn Backend>, store: Option<PathBuf>) -> Stream {
        let since = store
            .as_ref()
            .and_then(|file| std::fs::read_to_string(file).ok())
            .and_then(|text| text.trim().parse::<u64>().ok());
        let (arming, jobs) = std::sync::mpsc::channel();
        let inner = Arc::new(Inner {
            backend,
            arming,
            table: Mutex::default(),
            applying: Mutex::new(()),
            store,
            serial: AtomicU64::new(0),
            last: AtomicU64::new(since.unwrap_or(0)),
            routed: AtomicU64::new(0),
        });
        let weak = Arc::downgrade(&inner);
        let applier = weak.clone();
        std::thread::spawn(move || apply_jobs(&applier, &jobs));
        let sink: Sink = Arc::new(move |raw| {
            if let Some(inner) = Weak::upgrade(&weak) {
                inner.route(raw);
            }
        });
        let resumed = inner.backend.start(since, sink);
        match (since, resumed) {
            (Some(id), true) => log::info!("file stream: resumed from event {id}"),
            (Some(id), false) => {
                log::warn!("file stream: stored event {id} is unusable, starting from now");
            }
            (None, _) => log::info!("file stream: no stored event id, starting from now"),
        }
        Stream(inner)
    }

    /// Routes changes at or below `prefix` (as `scope` says) to `deliver`. Registrations of the
    /// very same prefix share its changes. It returns at once: arming the OS watch can take
    /// seconds on a busy Mac, and callers run it inside requests. One thread arms the watches,
    /// then sends this owner a rescan of `prefix`, since the path may have changed before the
    /// watch was armed.
    pub fn register(
        &self,
        prefix: &Path,
        scope: Scope,
        deliver: impl Fn(&Change) + Send + Sync + 'static,
    ) -> Handle {
        let prefix = real(prefix);
        let serial = self.0.serial.fetch_add(1, Ordering::Relaxed);
        let mut table = self.0.table.lock().unwrap_or_else(|e| e.into_inner());
        let deliver: Deliver = Arc::new(deliver);
        let owner = Owner {
            scope,
            deliver: Arc::clone(&deliver),
        };
        table
            .owners
            .entry(prefix.clone())
            .or_default()
            .push((serial, owner));
        self.0.rewatch(&mut table);
        drop(table);
        let _ = self.0.arming.send(Job::Arm {
            prefix: prefix.clone(),
            serial,
            deliver,
        });
        Handle {
            inner: Arc::clone(&self.0),
            prefix,
            serial,
        }
    }
}

/// Applies the planned backend calls of each job in turn, then sends a registration's owner a
/// rescan, unless its handle was dropped meanwhile. Ends when the stream does.
fn apply_jobs(stream: &Weak<Inner>, jobs: &Receiver<Job>) {
    for job in jobs {
        let Some(inner) = stream.upgrade() else {
            return;
        };
        inner.apply();
        inner.settle();
        let (prefix, serial, deliver) = match job {
            Job::Arm {
                prefix,
                serial,
                deliver,
            } => (prefix, serial, deliver),
            Job::Apply(rescans) => {
                drop(inner);
                for (deliver, path) in rescans {
                    deliver(&Change { path, rescan: true });
                }
                continue;
            }
        };
        let held = {
            let table = inner.table.lock().unwrap_or_else(|e| e.into_inner());
            table
                .owners
                .get(&prefix)
                .is_some_and(|owners| owners.iter().any(|(held, _)| *held == serial))
        };
        drop(inner);
        if held {
            deliver(&Change {
                path: prefix,
                rescan: true,
            });
        }
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        let mut table = self.inner.table.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(owners) = table.owners.get_mut(&self.prefix) {
            owners.retain(|(serial, _)| *serial != self.serial);
            if owners.is_empty() {
                table.owners.remove(&self.prefix);
            }
        }
        self.inner.rewatch(&mut table);
        drop(table);
        let _ = self.inner.arming.send(Job::Apply(Vec::new()));
    }
}

impl Drop for Inner {
    fn drop(&mut self) {
        self.persist();
    }
}

impl Inner {
    /// Watches the fewest roots that cover every owner.
    fn rewatch(&self, table: &mut Table) {
        let wanted: BTreeSet<(PathBuf, bool)> = table
            .owners
            .iter()
            .flat_map(|(prefix, owners)| owners.iter().map(move |(_, owner)| (prefix, owner)))
            .map(|(prefix, owner)| match owner.scope {
                Scope::Tree => (prefix.clone(), true),
                Scope::Folder => (prefix.clone(), false),
                Scope::File => (prefix.parent().unwrap_or(prefix).to_owned(), false),
            })
            .collect();
        let covered = |root: &(PathBuf, bool)| {
            wanted
                .iter()
                .any(|other| other.1 && other != root && root.0.starts_with(&other.0))
        };
        let wanted: BTreeSet<_> = wanted
            .iter()
            .filter(|root| !covered(root))
            .cloned()
            .collect();
        for (path, _) in table.active.difference(&wanted) {
            match table.waiting.remove(path) {
                Some(parent) => {
                    let shared = table.waiting.values().any(|other| *other == parent)
                        || wanted.iter().any(|root| root.0 == parent);
                    if !shared {
                        table.pending.push(Op::Unwatch(parent));
                    }
                }
                None => table.pending.push(Op::Unwatch(path.clone())),
            }
        }
        for (path, recursive) in wanted.difference(&table.active) {
            if path.exists() {
                table.pending.push(Op::Watch(path.clone(), *recursive));
            } else if let Some(parent) = path.ancestors().find(|p| p.is_dir()) {
                table.waiting.insert(path.clone(), parent.to_owned());
                table.pending.push(Op::Watch(parent.to_owned(), false));
            } else {
                log::warn!("file stream: cannot watch a path: not found");
            }
        }
        table.active = wanted;
    }

    /// Runs the planned backend calls in plan order, never under `table`.
    fn apply(&self) {
        let _turn = self.applying.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let ops =
                std::mem::take(&mut self.table.lock().unwrap_or_else(|e| e.into_inner()).pending);
            if ops.is_empty() {
                return;
            }
            for op in ops {
                match op {
                    Op::Watch(path, recursive) => {
                        if let Err(err) = self.backend.watch(&path, recursive) {
                            log::warn!("file stream: cannot watch a path: {err}");
                        }
                    }
                    Op::Unwatch(path) => self.backend.unwatch(&path),
                }
            }
        }
    }

    /// A root that did not exist is watched through an existing parent. For each waiting root
    /// that `moves` selects, watches again from its nearer parent; returns the roots that now
    /// exist, whose owners must read them once, since files may have come before the watch.
    fn retry_waiting(
        &self,
        table: &mut Table,
        moves: impl Fn(&Path, &Path) -> bool,
    ) -> Vec<PathBuf> {
        let moved: Vec<(PathBuf, PathBuf)> = table
            .waiting
            .iter()
            .filter(|(root, parent)| moves(root, parent))
            .map(|(root, parent)| (root.clone(), parent.clone()))
            .collect();
        for (root, parent) in &moved {
            table.waiting.remove(root);
            table.active.retain(|active| active.0 != *root);
            let shared = table.waiting.values().any(|other| other == parent)
                || table.active.iter().any(|active| active.0 == *parent);
            if !shared {
                table.pending.push(Op::Unwatch(parent.clone()));
            }
        }
        if !moved.is_empty() {
            self.rewatch(table);
        }
        moved
            .into_iter()
            .map(|(root, _)| root)
            .filter(|root| root.exists())
            .collect()
    }

    /// A folder made between the check for a waiting root's nearest parent and the OS arming
    /// that parent's watch raises no event. After a watch is armed, finds each waiting root's
    /// nearest parent again until it stays the one watched, and sends its owners a rescan.
    fn settle(&self) {
        loop {
            let (moved, rescans) = {
                let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
                let before = table.waiting.clone();
                let made = self.retry_waiting(&mut table, |root, parent| {
                    root.ancestors()
                        .find(|near| near.is_dir())
                        .is_some_and(|near| near != parent)
                });
                let moved = before != table.waiting || !made.is_empty();
                let rescans: Vec<(Deliver, PathBuf)> = made
                    .into_iter()
                    .flat_map(|root| {
                        owner_of(&table, &root)
                            .into_iter()
                            .map(move |deliver| (deliver, root.clone()))
                    })
                    .collect();
                (moved, rescans)
            };
            self.apply();
            for (deliver, path) in rescans {
                deliver(&Change { path, rescan: true });
            }
            if !moved {
                return;
            }
        }
    }

    fn route(&self, raw: Raw) {
        if let Some(id) = raw.id {
            self.last.fetch_max(id, Ordering::Relaxed);
        }
        let (target, rescans) = {
            let mut table = self.table.lock().unwrap_or_else(|e| e.into_inner());
            let made = self.retry_waiting(&mut table, |root, parent| {
                root.starts_with(&raw.path) && raw.path.starts_with(parent) && raw.path != parent
            });
            let rescans: Vec<(Deliver, PathBuf)> = made
                .into_iter()
                .flat_map(|root| {
                    owner_of(&table, &root)
                        .into_iter()
                        .map(move |deliver| (deliver, root.clone()))
                })
                .collect();
            (owner_of(&table, &raw.path), rescans)
        };
        // Arming waits on the OS, and this thread routes every event: the worker does it.
        let _ = self.arming.send(Job::Apply(rescans));
        if target.is_empty() {
            return;
        }
        let change = Change {
            path: raw.path,
            rescan: raw.rescan,
        };
        for deliver in &target {
            deliver(&change);
        }
        if self.routed.fetch_add(1, Ordering::Relaxed) % PERSIST_EVERY == PERSIST_EVERY - 1 {
            self.persist();
        }
    }

    fn persist(&self) {
        let last = self.last.load(Ordering::Relaxed);
        if let (Some(file), true) = (&self.store, last > 0) {
            let _ = std::fs::write(file, last.to_string());
        }
    }
}

/// The owners of the longest prefix that covers `path`; none when the path is build noise below it.
fn owner_of(table: &Table, path: &Path) -> Vec<Deliver> {
    for prefix in path.ancestors() {
        let Some(owners) = table.owners.get(prefix) else {
            continue;
        };
        let reached: Vec<Deliver> = owners
            .iter()
            .filter(|(_, owner)| match owner.scope {
                Scope::Tree => true,
                Scope::Folder => path == prefix || path.parent() == Some(prefix),
                Scope::File => path == prefix,
            })
            .map(|(_, owner)| Arc::clone(&owner.deliver))
            .collect();
        if !reached.is_empty() {
            return if noise(path, prefix) {
                Vec::new()
            } else {
                reached
            };
        }
    }
    Vec::new()
}

/// `target/`, `node_modules/` and `.git/objects` below `prefix`.
fn noise(path: &Path, prefix: &Path) -> bool {
    let below = path.strip_prefix(prefix).unwrap_or(path);
    let mut parts = below.components().filter_map(|part| match part {
        Component::Normal(name) => name.to_str(),
        _ => None,
    });
    let mut after_git = false;
    parts.any(|name| {
        let hit = matches!(name, "target" | "node_modules") || (after_git && name == "objects");
        after_git = name == ".git";
        hit
    })
}

/// `path` with its nearest existing ancestor resolved: events name real paths, and a temp folder
/// is a link on macOS.
fn real(path: &Path) -> PathBuf {
    let mut rest = Vec::new();
    let mut head = path;
    loop {
        if let Ok(resolved) = head.canonicalize() {
            return rest.iter().rev().fold(resolved, |all, name| all.join(name));
        }
        match (head.parent(), head.file_name()) {
            (Some(parent), Some(name)) => {
                rest.push(name);
                head = parent;
            }
            _ => return path.to_owned(),
        }
    }
}

#[derive(Default)]
struct Notify {
    watcher: Mutex<Option<notify::RecommendedWatcher>>,
    /// The watched roots, which the watcher's callback reads to drop build noise before queueing.
    roots: Arc<RwLock<BTreeSet<PathBuf>>>,
}

impl Backend for Notify {
    /// The `notify` crate reports no event ids, so it always starts from now.
    fn start(&self, _since: Option<u64>, sink: Sink) -> bool {
        // A watch or unwatch waits on the watcher's event thread, so that thread only queues: the
        // routing, its backend calls and the owners' callbacks run on this one.
        let (queue, events) = std::sync::mpsc::channel();
        let roots = Arc::clone(&self.roots);
        let watcher = notify::recommended_watcher(move |event: notify::Result<notify::Event>| {
            let Ok(event) = event else { return };
            if event.kind.is_access() {
                return;
            }
            let rescan = event.need_rescan();
            for path in event.paths {
                let roots = roots.read().unwrap_or_else(|e| e.into_inner());
                let covering = path.ancestors().find(|root| roots.contains(*root));
                if covering.is_some_and(|root| noise(&path, root)) {
                    continue;
                }
                drop(roots);
                let _ = queue.send(Raw {
                    path,
                    rescan,
                    id: None,
                });
            }
        });
        std::thread::spawn(move || {
            for raw in events {
                sink(raw);
            }
        });
        match watcher {
            Ok(watcher) => *self.watcher.lock().unwrap_or_else(|e| e.into_inner()) = Some(watcher),
            Err(err) => log::warn!("file stream: no watcher: {err}"),
        }
        false
    }

    fn watch(&self, path: &Path, recursive: bool) -> io::Result<()> {
        use notify::Watcher;
        let mut guard = self.watcher.lock().unwrap_or_else(|e| e.into_inner());
        let watcher = guard
            .as_mut()
            .ok_or_else(|| io::Error::other("no watcher"))?;
        let mode = if recursive {
            notify::RecursiveMode::Recursive
        } else {
            notify::RecursiveMode::NonRecursive
        };
        watcher.watch(path, mode).map_err(io::Error::other)?;
        self.roots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .insert(path.to_owned());
        Ok(())
    }

    fn unwatch(&self, path: &Path) {
        use notify::Watcher;
        self.roots
            .write()
            .unwrap_or_else(|e| e.into_inner())
            .remove(path);
        if let Some(watcher) = self
            .watcher
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .as_mut()
        {
            let _ = watcher.unwatch(path);
        }
    }
}

static SHARED: OnceLock<Stream> = OnceLock::new();

/// Starts the Daemon's stream, keeping its last event id in `store`. The first call wins.
pub fn open(store: PathBuf) -> &'static Stream {
    SHARED.get_or_init(|| Stream::new(Box::new(Notify::default()), Some(store)))
}

/// The Daemon's stream, started without a stored id when nothing opened it first.
pub fn shared() -> &'static Stream {
    SHARED.get_or_init(|| Stream::new(Box::new(Notify::default()), None))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::AtomicUsize;

    #[derive(Default)]
    struct Fake {
        started: AtomicUsize,
        since: Mutex<Option<Option<u64>>>,
        usable: bool,
        crawls: AtomicUsize,
        sink: Mutex<Option<Sink>>,
        watched: Mutex<Vec<PathBuf>>,
        /// A folder the OS makes while it arms the next watch, as a writer does in that gap.
        makes: Mutex<Option<PathBuf>>,
        slow: Mutex<Option<std::sync::mpsc::Receiver<()>>>,
    }

    struct Seam(Arc<Fake>);

    impl Backend for Seam {
        fn start(&self, since: Option<u64>, sink: Sink) -> bool {
            self.0.started.fetch_add(1, Ordering::SeqCst);
            *self.0.since.lock().unwrap() = Some(since);
            *self.0.sink.lock().unwrap() = Some(sink);
            since.is_some() && self.0.usable
        }
        fn watch(&self, path: &Path, _recursive: bool) -> io::Result<()> {
            self.0.watched.lock().unwrap().push(path.to_owned());
            if let Some(folder) = self.0.makes.lock().unwrap().take() {
                std::fs::create_dir_all(folder).unwrap();
            }
            if let Some(slow) = self.0.slow.lock().unwrap().take() {
                let _ = slow.recv_timeout(std::time::Duration::from_secs(5));
            }
            Ok(())
        }
        fn unwatch(&self, path: &Path) {
            self.0.watched.lock().unwrap().retain(|p| p != path);
        }
    }

    impl Fake {
        fn send(&self, path: &Path, rescan: bool, id: Option<u64>) {
            let sink = self.sink.lock().unwrap().clone().unwrap();
            sink(Raw {
                path: path.to_owned(),
                rescan,
                id,
            });
        }
    }

    fn stream(usable: bool, store: Option<PathBuf>) -> (Arc<Fake>, Stream) {
        let fake = Arc::new(Fake {
            usable,
            ..Fake::default()
        });
        let stream = Stream::new(Box::new(Seam(Arc::clone(&fake))), store);
        (fake, stream)
    }

    type Seen = Arc<Mutex<Vec<(PathBuf, bool)>>>;

    /// Waits until `seen` holds `count` changes: owners are told once their watch is armed.
    fn wait_for(seen: &Seen, count: usize) {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while seen.lock().unwrap().len() < count {
            assert!(
                std::time::Instant::now() < deadline,
                "owner told {} of {count} changes",
                seen.lock().unwrap().len()
            );
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
    }

    /// Registers an owner, waits for its watch to be armed (the rescan of FE8927h), and forgets
    /// that rescan: `seen` then holds only what the test sends.
    fn owner(stream: &Stream, prefix: &Path, scope: Scope) -> (Handle, Seen) {
        let (handle, seen) = register_unarmed(stream, prefix, scope);
        wait_for(&seen, 1);
        seen.lock().unwrap().clear();
        (handle, seen)
    }

    fn register_unarmed(stream: &Stream, prefix: &Path, scope: Scope) -> (Handle, Seen) {
        let seen = Seen::default();
        let sink = Arc::clone(&seen);
        let handle = stream.register(prefix, scope, move |change| {
            sink.lock()
                .unwrap()
                .push((change.path.clone(), change.rescan));
        });
        (handle, seen)
    }

    #[test]
    fn r5220_a_slow_watch_leaves_the_async_workers_running_other_tasks() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let (release, slow) = std::sync::mpsc::channel();
        *fake.slow.lock().unwrap() = Some(slow);
        let stream = Arc::new(stream);
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .enable_all()
            .build()
            .unwrap();
        let started = std::time::Instant::now();
        let (armed, told) = std::sync::mpsc::channel();
        let handle = runtime.block_on(async move {
            let watching = tokio::spawn(async move {
                stream.register(&root, Scope::Tree, move |_| {
                    let _ = armed.send(());
                })
            });
            tokio::task::yield_now().await;
            let other = tokio::spawn(async move { release.send(()).unwrap() });
            other.await.unwrap();
            watching.await.unwrap()
        });
        assert!(
            started.elapsed() < std::time::Duration::from_secs(4),
            "another task waited {:?} on the watch",
            started.elapsed()
        );
        // The watch is armed on its own thread; the handle stays until the owner is told.
        told.recv_timeout(std::time::Duration::from_secs(5))
            .unwrap();
        drop(handle);
    }

    #[test]
    fn fe8927a_stream_opens_one_watcher_for_all_owners() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let mut owners = Vec::new();
        for n in 0..40 {
            let folder = root.join(format!("transcripts-{n}"));
            std::fs::create_dir(&folder).unwrap();
            owners.push(owner(&stream, &folder.join("a.jsonl"), Scope::File));
        }
        owners.push(owner(&stream, &root, Scope::Tree));
        assert_eq!(fake.started.load(Ordering::SeqCst), 1);
        // The Tree root covers every transcript folder under it.
        assert_eq!(fake.watched.lock().unwrap().as_slice(), [root]);
    }

    #[test]
    fn fe8927b_fifty_worktrees_fifty_events_one_owner_each() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let owners: Vec<_> = (0..50)
            .map(|n| owner(&stream, &root.join(format!("wt{n}")), Scope::Tree))
            .collect();
        for n in 0..50 {
            fake.send(&root.join(format!("wt{n}/src/lib.rs")), false, None);
        }
        for (n, (_, seen)) in owners.iter().enumerate() {
            let seen = seen.lock().unwrap();
            assert_eq!(seen.len(), 1);
            assert!(seen[0].0.starts_with(root.join(format!("wt{n}"))));
        }
    }

    #[test]
    fn fe8927b_longest_prefix_wins_and_dropped_handle_goes_quiet() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let (_outer, outer) = owner(&stream, &root, Scope::Tree);
        let (inner_handle, inner) = owner(&stream, &root.join("wt"), Scope::Tree);
        fake.send(&root.join("wt/a"), false, None);
        fake.send(&root.join("b"), false, None);
        fake.send(
            &root.parent().unwrap().join("elsewhere-fe8927"),
            false,
            None,
        );
        assert_eq!(inner.lock().unwrap().len(), 1);
        assert_eq!(outer.lock().unwrap().len(), 1);
        drop(inner_handle);
        fake.send(&root.join("wt/a"), false, None);
        assert_eq!(inner.lock().unwrap().len(), 1);
        assert_eq!(outer.lock().unwrap().len(), 2);
        assert_eq!(fake.started.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn fe8927c_real_watcher_drops_noise_before_its_queue() {
        let dir = tempfile::tempdir().unwrap();
        let root = real(dir.path());
        std::fs::create_dir_all(root.join("target")).unwrap();
        let (tx, rx) = std::sync::mpsc::channel::<PathBuf>();
        let backend = Notify::default();
        backend.start(
            None,
            Arc::new(move |raw| {
                let _ = tx.send(raw.path);
            }),
        );
        backend.watch(&root, true).unwrap();
        std::fs::write(root.join("target/out.o"), "x").unwrap();
        std::fs::write(root.join("kept.txt"), "x").unwrap();
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        loop {
            let left = deadline.saturating_duration_since(std::time::Instant::now());
            let path = rx.recv_timeout(left).expect("no event for kept.txt");
            assert!(!path.starts_with(root.join("target")));
            if path.ends_with("kept.txt") {
                break;
            }
        }
    }

    #[test]
    fn fe8927c_target_node_modules_git_objects_never_wake_owners_or_daemon() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let (_handle, seen) = owner(&stream, &root, Scope::Tree);
        for n in 0..10_000 {
            fake.send(&root.join(format!("target/debug/deps/f{n}")), false, None);
        }
        fake.send(&root.join("web/node_modules/x/index.js"), false, None);
        fake.send(&root.join(".git/objects/ab/cdef"), false, None);
        assert!(seen.lock().unwrap().is_empty());
        fake.send(&root.join(".git/HEAD"), false, None);
        fake.send(&root.join(".git/refs/heads/main"), false, None);
        assert_eq!(seen.lock().unwrap().len(), 2);
    }

    #[test]
    fn fe8927d_restart_resumes_from_stored_event_id_without_crawl() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let store = root.join("event-id");
        let (fake, first) = stream(true, Some(store.clone()));
        let (handle, _) = owner(&first, &root, Scope::Tree);
        fake.send(&root.join("a"), false, Some(41));
        fake.send(&root.join("b"), false, Some(42));
        drop(handle);
        drop(first);
        // The worker may hold the stream a moment longer; it stores the id when the last holder lets go.
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !store.exists() {
            assert!(std::time::Instant::now() < deadline, "no stored event id");
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        let (fake, second) = stream(true, Some(store));
        assert_eq!(*fake.since.lock().unwrap(), Some(Some(42)));
        let (_handle, seen) = owner(&second, &root, Scope::Tree);
        fake.send(&root.join("c"), false, Some(43));
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(fake.crawls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn fe8927d_unusable_id_starts_from_now() {
        let dir = tempfile::tempdir().unwrap();
        let store = dir.path().join("event-id");
        std::fs::write(&store, "7").unwrap();
        let (fake, stream) = stream(false, Some(store));
        assert_eq!(*fake.since.lock().unwrap(), Some(Some(7)));
        let (_handle, seen) = owner(&stream, dir.path(), Scope::Tree);
        fake.send(&dir.path().canonicalize().unwrap().join("a"), false, None);
        assert_eq!(seen.lock().unwrap().len(), 1);
        assert_eq!(fake.crawls.load(Ordering::SeqCst), 0);
    }

    #[test]
    fn fe8927g_a_folder_made_while_its_parent_is_armed_still_wakes_its_owner() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let queue = root.join("a/b");
        let (fake, stream) = stream(false, None);
        *fake.makes.lock().unwrap() = Some(queue.clone());
        let (_owner, seen) = register_unarmed(&stream, &queue, Scope::Folder);
        // One rescan for the folder made in the gap, one for the armed watch (FE8927h).
        wait_for(&seen, 2);
        assert_eq!(
            *seen.lock().unwrap(),
            [(queue.clone(), true), (queue.clone(), true)]
        );
        assert_eq!(fake.watched.lock().unwrap().last(), Some(&queue));
    }

    #[test]
    fn fe8927e_rescan_reaches_only_the_folders_owner() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let (_a, a) = owner(&stream, &root.join("a"), Scope::Tree);
        let (_b, b) = owner(&stream, &root.join("b"), Scope::Tree);
        fake.send(&root.join("a/sub"), true, None);
        assert_eq!(*a.lock().unwrap(), [(root.join("a/sub"), true)]);
        assert!(b.lock().unwrap().is_empty());
    }

    #[test]
    fn fe8927h_an_owner_is_told_to_rescan_once_its_watch_is_armed() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        let (fake, stream) = stream(false, None);
        let (release, slow) = std::sync::mpsc::channel();
        *fake.slow.lock().unwrap() = Some(slow);
        let (_handle, seen) = register_unarmed(&stream, &root, Scope::Tree);
        // The slow watch holds the arming thread, yet register has returned.
        assert!(seen.lock().unwrap().is_empty());
        release.send(()).unwrap();
        wait_for(&seen, 1);
        assert_eq!(*seen.lock().unwrap(), [(root.clone(), true)]);
        assert_eq!(fake.watched.lock().unwrap().as_slice(), [root]);
    }

    #[test]
    fn fe8927f_no_notify_watcher_outside_the_stream_module() {
        let crates = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
        let mut stack = vec![crates];
        let mut found = Vec::new();
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap().flatten() {
                let path = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if path.is_dir() {
                    // `perf` drives another product's core, never the Daemon.
                    if !matches!(name.as_str(), "target" | "tests" | "node_modules" | "perf") {
                        stack.push(path);
                    }
                } else if name.ends_with(".rs")
                    && !name.contains("test")
                    && name != "file_stream.rs"
                    && std::fs::read_to_string(&path)
                        .unwrap()
                        .contains("notify::recommended_watcher")
                {
                    found.push(path);
                }
            }
        }
        assert!(found.is_empty(), "watcher outside the stream: {found:?}");
    }
}
