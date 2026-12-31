use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant, SystemTime};

use agents::guard::marks::{Mark, Marks};
use contracts::project::{
    AgentLoad, FseventsdBlame, LoadLevel, LoadProgram, ResourcesChangedEvent,
};

use crate::churn::{DirCounts, churn_until};
use crate::{Conn, Daemon};
use rpc::RpcError;

const READ_EVERY: Duration = Duration::from_secs(5);
const HIGH_CORES: f64 = 0.5;
const HEAVY_CORES: f64 = 2.0;
const TOP: usize = 3;
const WRITE_STEP: u64 = 100_000;
const FSEVENTSD_BYTES: u64 = 4 << 30;
const FSEVENTSD_CORES: f64 = 1.0;
const FOOTPRINT_STEP: u64 = 100_000_000;
const FOOTPRINT_EVERY: Duration = Duration::from_secs(30);
const FOOTPRINT_HOT_EVERY: Duration = Duration::from_secs(300);
const SWELLING_BYTES: u64 = 256 << 20;
const TOP_AT_LEAST_EVERY: Duration = Duration::from_secs(600);

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owner {
    pub(crate) id: String,
    pub(crate) program: Option<u32>,
    pub(crate) worktree: Option<PathBuf>,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scanned {
    pub(crate) pid: u32,
    pub(crate) parent: Option<u32>,
    pub(crate) name: String,
    pub(crate) cores: f64,
    pub(crate) written_per_sec: u64,
    pub(crate) mark: Option<String>,
    pub(crate) cwd: Option<PathBuf>,
}

pub(crate) trait Machine: Send {
    fn read(&mut self) -> Option<(f64, f64)>;
    fn load(&mut self) -> Option<f64>;
    fn cores(&self) -> usize;
    fn scan(&mut self) -> Vec<Scanned>;
    fn footprint(&mut self, pid: u32) -> Option<u64>;
    fn churn(&mut self, worktrees: &[&Path]) -> HashMap<PathBuf, DirCounts>;
    fn forget(&mut self);
}

fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, usize::from)
}

pub(crate) fn loads(
    machine: &mut dyn Machine,
    owners: impl FnOnce() -> Vec<Owner>,
) -> HashMap<String, AgentLoad> {
    let cores = machine.cores() as f64;
    if !machine.load().is_some_and(|load| load > cores) {
        machine.forget();
        return HashMap::new();
    }
    let procs = machine.scan();
    if procs.iter().map(|p| p.cores).sum::<f64>() < HIGH_CORES
        && !procs.iter().any(|p| p.name == "fseventsd")
    {
        return HashMap::new();
    }
    let owners = owners();
    let members = charge(&procs, &owners);
    let mut found = loads_of(&members);
    if let Some((id, blame)) = fseventsd_blame(machine, &procs, &owners) {
        let load = members
            .get(id.as_str())
            .map_or_else(|| load_of(&[]), |m| load_of(m));
        found.insert(
            id,
            AgentLoad {
                fseventsd: Some(Box::new(blame)),
                ..load
            },
        );
    }
    found
}

fn fseventsd_blame(
    machine: &mut dyn Machine,
    procs: &[Scanned],
    owners: &[Owner],
) -> Option<(String, FseventsdBlame)> {
    let daemon = procs.iter().find(|p| p.name == "fseventsd");
    let memory = daemon.and_then(|p| machine.footprint(p.pid)).unwrap_or(0);
    let cores = daemon.map_or(0.0, |p| p.cores);
    let hot = memory >= FSEVENTSD_BYTES || cores >= FSEVENTSD_CORES;
    let sole = sole_worktrees(owners);
    if !hot {
        return None;
    }
    let roots: Vec<&Path> = sole.iter().map(|(root, _)| *root).collect();
    let churn = machine.churn(&roots);
    let (id, counts) = sole
        .iter()
        .filter_map(|(root, id)| Some((*id, churn.get(*root)?)))
        .max_by_key(|(id, counts)| (counts.values().sum::<u64>(), Reverse(*id)))
        .filter(|(_, counts)| !counts.is_empty())?;
    let mut dirs: Vec<(&String, &u64)> = counts.iter().collect();
    dirs.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
    Some((
        id.to_owned(),
        FseventsdBlame {
            memory_bytes: memory / FOOTPRINT_STEP * FOOTPRINT_STEP,
            cores: tenths(cores),
            dirs: dirs
                .into_iter()
                .take(TOP)
                .map(|(dir, _)| dir.clone())
                .collect(),
        },
    ))
}

fn loads_of(members: &HashMap<&str, Vec<&Scanned>>) -> HashMap<String, AgentLoad> {
    members
        .iter()
        .filter(|(_, procs)| procs.iter().map(|p| p.cores).sum::<f64>() >= HIGH_CORES)
        .map(|(id, procs)| ((*id).to_owned(), load_of(procs)))
        .collect()
}

fn charge<'a>(procs: &'a [Scanned], owners: &'a [Owner]) -> HashMap<&'a str, Vec<&'a Scanned>> {
    let mut children: HashMap<u32, Vec<u32>> = HashMap::new();
    for p in procs {
        if let Some(parent) = p.parent {
            children.entry(parent).or_default().push(p.pid);
        }
    }
    let mut charged: HashMap<u32, &str> = HashMap::new();
    for owner in owners {
        let mut todo: Vec<u32> = owner.program.into_iter().collect();
        while let Some(pid) = todo.pop() {
            if charged.contains_key(&pid) {
                continue;
            }
            charged.insert(pid, &owner.id);
            todo.extend(children.get(&pid).into_iter().flatten());
        }
    }
    let ids: HashSet<&str> = owners.iter().map(|o| o.id.as_str()).collect();
    let worktrees = sole_worktrees(owners);
    for p in procs {
        if charged.contains_key(&p.pid) {
            continue;
        }
        let marked = p.mark.as_deref().and_then(|id| ids.get(id).copied());
        let inside = || {
            let cwd = p.cwd.as_deref()?;
            worktrees
                .iter()
                .find(|(worktree, _)| cwd.starts_with(worktree))
                .map(|(_, id)| *id)
        };
        if let Some(id) = marked.or_else(inside) {
            charged.insert(p.pid, id);
        }
    }
    let mut members: HashMap<&str, Vec<&Scanned>> = HashMap::new();
    for p in procs {
        if let Some(id) = charged.get(&p.pid) {
            members.entry(id).or_default().push(p);
        }
    }
    members
}

fn sole_worktrees(owners: &[Owner]) -> Vec<(&Path, &str)> {
    let mut sharers: HashMap<&Path, Vec<&str>> = HashMap::new();
    for owner in owners {
        if let Some(worktree) = &owner.worktree {
            sharers.entry(worktree).or_default().push(&owner.id);
        }
    }
    sharers
        .into_iter()
        .filter_map(|(worktree, ids)| match ids.as_slice() {
            [id] => Some((worktree, *id)),
            _ => None,
        })
        .collect()
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn load_of(procs: &[&Scanned]) -> AgentLoad {
    let cores: f64 = procs.iter().map(|p| p.cores).sum();
    let level = if cores >= HEAVY_CORES {
        LoadLevel::Heavy
    } else {
        LoadLevel::High
    };
    let mut by_name: HashMap<&str, f64> = HashMap::new();
    for p in procs {
        *by_name.entry(&p.name).or_default() += p.cores;
    }
    let mut top: Vec<LoadProgram> = by_name
        .into_iter()
        .map(|(name, cores)| LoadProgram {
            name: name.to_owned(),
            cores: tenths(cores),
        })
        .filter(|p| p.cores > 0.0)
        .collect();
    top.sort_by(|a, b| b.cores.total_cmp(&a.cores).then(a.name.cmp(&b.name)));
    top.truncate(TOP);
    let written: u64 = procs.iter().map(|p| p.written_per_sec).sum();
    AgentLoad {
        level,
        cores: tenths(cores),
        top,
        written_bytes_per_sec: written / WRITE_STEP * WRITE_STEP,
        fseventsd: None,
    }
}

fn top_memory(output: &str) -> Option<u64> {
    let word = output.lines().rev().find(|l| !l.trim().is_empty())?.trim();
    let word = word.trim_end_matches(['+', '-']);
    let (digits, unit) = word.split_at(word.len().checked_sub(1)?);
    let scale = match unit {
        "B" => 1.0,
        "K" => 1024.0,
        "M" => 1024.0 * 1024.0,
        "G" => 1024.0 * 1024.0 * 1024.0,
        "T" => 1024.0 * 1024.0 * 1024.0 * 1024.0,
        _ => return None,
    };
    Some((digits.parse::<f64>().ok()? * scale) as u64)
}

fn ps_resident(output: &str) -> Option<u64> {
    Some(output.trim().parse::<u64>().ok()? * 1024)
}

#[derive(serde::Serialize, serde::Deserialize)]
struct CachedFootprint {
    pid: u32,
    bytes: u64,
    at_unix_secs: u64,
}

fn shared_footprint_path() -> PathBuf {
    let uid = rustix::process::getuid().as_raw();
    std::env::temp_dir().join(format!("roundup-fseventsd-{uid}.json"))
}

fn read_cached_footprint(path: &Path) -> Option<CachedFootprint> {
    let bytes = std::fs::read(path).ok()?;
    serde_json::from_slice(&bytes).ok()
}

fn write_cached_footprint(path: &Path, entry: &CachedFootprint) -> std::io::Result<()> {
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    std::io::Write::write_all(&mut temp, &serde_json::to_vec(entry)?)?;
    temp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

fn cache_lock_file(path: &Path) -> std::io::Result<std::fs::File> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    std::fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(name)
}

fn cache_fresh(entry: &CachedFootprint, pid: u32, now_secs: u64, max_age: Duration) -> bool {
    if entry.pid != pid {
        return false;
    }
    let effective_age = if entry.bytes >= FSEVENTSD_BYTES {
        max_age.max(FOOTPRINT_HOT_EVERY)
    } else {
        max_age
    };
    now_secs
        .checked_sub(entry.at_unix_secs)
        .is_some_and(|age| age < effective_age.as_secs())
}

fn shared_top(
    path: &Path,
    pid: u32,
    now_secs: u64,
    max_age: Duration,
    run_top: impl FnOnce() -> Option<u64>,
) -> Option<u64> {
    if let Some(entry) = read_cached_footprint(path)
        && cache_fresh(&entry, pid, now_secs, max_age)
    {
        return Some(entry.bytes);
    }
    let Ok(file) = cache_lock_file(path) else {
        return run_top();
    };
    let mut lock = fd_lock::RwLock::new(file);
    let Ok(_guard) = lock.write() else {
        return run_top();
    };
    if let Some(entry) = read_cached_footprint(path)
        && cache_fresh(&entry, pid, now_secs, max_age)
    {
        return Some(entry.bytes);
    }
    let bytes = run_top()?;
    let entry = CachedFootprint {
        pid,
        bytes,
        at_unix_secs: now_secs,
    };
    let _ = write_cached_footprint(path, &entry);
    Some(bytes)
}

#[derive(Default)]
struct Footprint {
    asked: Option<Instant>,
    topped: Option<Instant>,
    bytes: Option<u64>,
}

impl Footprint {
    fn read(
        &mut self,
        now: Instant,
        resident: impl FnOnce() -> Option<u64>,
        top: impl FnOnce() -> Option<u64>,
    ) -> Option<u64> {
        let within =
            |at: Option<Instant>, age| at.is_some_and(|at| now.saturating_duration_since(at) < age);
        if within(self.asked, FOOTPRINT_EVERY) {
            return self.bytes;
        }
        self.asked = Some(now);
        if self.bytes.is_some_and(|bytes| bytes >= FSEVENTSD_BYTES)
            && within(self.topped, FOOTPRINT_HOT_EVERY)
        {
            return self.bytes;
        }
        let swelling = |bytes: Option<u64>| bytes.is_none_or(|bytes| bytes >= SWELLING_BYTES);
        if !within(self.topped, TOP_AT_LEAST_EVERY) || swelling(self.bytes) || swelling(resident())
        {
            self.topped = Some(now);
            self.bytes = top();
        }
        self.bytes
    }
}

struct LiveMachine {
    system: sysinfo::System,
    sockets: Vec<OsString>,
    project: OsString,
    marks: Marks,
    scanned: Option<Instant>,
    footprint: Footprint,
    changed: HashMap<PathBuf, SystemTime>,
    churned: Option<Instant>,
    churn_cache: HashMap<PathBuf, DirCounts>,
    one: Option<f64>,
}

impl LiveMachine {
    fn new(sockets: Vec<OsString>, project: OsString) -> Self {
        Self {
            system: sysinfo::System::new(),
            marks: Marks::new(sockets.clone(), project.clone(), |socket| {
                std::os::unix::net::UnixStream::connect(socket).is_ok()
            }),
            project,
            sockets,
            scanned: None,
            footprint: Footprint::default(),
            changed: HashMap::new(),
            churned: None,
            churn_cache: HashMap::new(),
            one: None,
        }
    }
}

impl Machine for LiveMachine {
    fn read(&mut self) -> Option<(f64, f64)> {
        let average = sysinfo::System::load_average();
        self.one = Some(average.one).filter(|load| *load >= 0.0);
        self.one.map(|one| (one, average.five.max(0.0)))
    }

    fn load(&mut self) -> Option<f64> {
        self.one
    }

    fn cores(&self) -> usize {
        cores()
    }

    fn scan(&mut self) -> Vec<Scanned> {
        use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, UpdateKind};
        self.system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_cpu()
                .with_disk_usage()
                .with_cwd(UpdateKind::OnlyIfNotSet),
        );
        let unread: Vec<Pid> = self
            .system
            .processes()
            .values()
            .filter(|p| !self.marks.knows(p.pid().as_u32(), p.start_time()))
            .map(sysinfo::Process::pid)
            .collect();
        if !unread.is_empty() {
            self.system.refresh_processes_specifics(
                ProcessesToUpdate::Some(&unread),
                false,
                ProcessRefreshKind::nothing().with_environ(UpdateKind::Always),
            );
        }
        let now = Instant::now();
        let elapsed = self.scanned.replace(now).map(|at| now - at);
        let own = std::process::id();
        let mut live = HashSet::new();
        let found = self
            .system
            .processes()
            .values()
            .filter(|p| p.thread_kind().is_none() && p.pid().as_u32() != own)
            .map(|p| {
                let pid = p.pid().as_u32();
                live.insert((pid, p.start_time()));
                let mark = match self.marks.mark(pid, p.start_time(), &HashSet::new(), || {
                    p.environ().to_vec()
                }) {
                    Mark::Agent(id) => Some(id),
                    _ => None,
                };
                let written_per_sec = elapsed.filter(|e| !e.is_zero()).map_or(0, |e| {
                    (p.disk_usage().written_bytes as f64 / e.as_secs_f64()) as u64
                });
                Scanned {
                    pid,
                    parent: p.parent().map(Pid::as_u32),
                    name: p.name().to_string_lossy().into_owned(),
                    cores: if elapsed.is_some() {
                        f64::from(p.cpu_usage()) / 100.0
                    } else {
                        0.0
                    },
                    written_per_sec,
                    mark,
                    cwd: p.cwd().map(Path::to_path_buf),
                }
            })
            .collect();
        self.marks.keep(&live);
        found
    }

    fn footprint(&mut self, pid: u32) -> Option<u64> {
        let pid_str = pid.to_string();
        let ask = |program: &str, args: &[&str]| {
            let out =
                rpc::busy::output(rpc::busy::command(program).args(args).arg(&pid_str)).ok()?;
            Some(String::from_utf8_lossy(&out.stdout).into_owned())
        };
        let cache = shared_footprint_path();
        let now_secs = u64::try_from(provenance::now_ms()).unwrap_or(0) / 1000;
        self.footprint.read(
            Instant::now(),
            || ps_resident(&ask("/bin/ps", &["-o", "rss=", "-p"])?),
            || {
                shared_top(&cache, pid, now_secs, FOOTPRINT_EVERY, || {
                    top_memory(&ask("/usr/bin/top", &["-l", "1", "-stats", "mem", "-pid"])?)
                })
            },
        )
    }

    fn churn(&mut self, worktrees: &[&Path]) -> HashMap<PathBuf, DirCounts> {
        let now = Instant::now();
        if self
            .churned
            .is_some_and(|at| now.saturating_duration_since(at) < FOOTPRINT_EVERY)
        {
            return self.churn_cache.clone();
        }
        self.churned = Some(now);
        let deadline = now + crate::churn::BUDGET;
        let counts: HashMap<PathBuf, DirCounts> = worktrees
            .iter()
            .map(|root| {
                let (counts, newest) =
                    churn_until(root, self.changed.get(*root).copied(), deadline);
                if let Some(newest) = newest {
                    self.changed.insert(root.to_path_buf(), newest);
                }
                (root.to_path_buf(), counts)
            })
            .collect();
        self.churn_cache = counts.clone();
        counts
    }

    fn forget(&mut self) {
        if self.scanned.take().is_some() {
            let footprint = std::mem::take(&mut self.footprint);
            *self = Self {
                footprint,
                ..Self::new(
                    std::mem::take(&mut self.sockets),
                    std::mem::take(&mut self.project),
                )
            };
        }
    }
}

impl Daemon {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    pub fn start_mac_load(self: &Arc<Self>, retained: &[PathBuf]) -> std::io::Result<()> {
        let daemon = Arc::downgrade(self);
        let machine = Arc::new(parking_lot::Mutex::new(LiveMachine::new(
            crate::memory_guard::own_sockets(retained)?,
            self.data_dir.clone().into_os_string(),
        )));
        tokio::spawn(async move {
            let mut timer = tokio::time::interval(READ_EVERY);
            timer.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
            timer.tick().await;
            loop {
                timer.tick().await;
                let Some(daemon) = Weak::upgrade(&daemon) else {
                    break;
                };
                let machine = Arc::clone(&machine);
                let read = Arc::clone(&daemon);
                let Ok((averages, now)) = tokio::task::spawn_blocking(move || {
                    let mut machine = machine.lock();
                    let averages = machine.read();
                    (averages, loads(&mut *machine, || read.load_owners()))
                })
                .await
                else {
                    break;
                };
                if let Some((one, five)) = averages
                    && let Some(mac) = daemon.resources.set_mac(one, five, cores())
                {
                    daemon.bus.emit(
                        contracts::Actor::daemon(),
                        contracts::EventData::MacLoadChanged(mac),
                    );
                }
                for id in daemon.resources.set_loads(now) {
                    daemon
                        .bus
                        .emit(contracts::Actor::daemon(), daemon.resources_changed(id));
                }
            }
        });
        Ok(())
    }

    fn load_owners(&self) -> Vec<Owner> {
        let programs: HashMap<String, u32> = self.agents.running_programs().into_iter().collect();
        let Ok(nodes) = self.rail.tree() else {
            return Vec::new();
        };
        nodes
            .into_iter()
            .filter_map(|node| {
                let program = programs.get(&node.base.id).copied();
                if program.is_none()
                    && node
                        .status()
                        .is_some_and(|status| status.kind == contracts::Kind::Done)
                {
                    return None;
                }
                let worktree = node.worktree().map(|w| {
                    let path = PathBuf::from(w.path);
                    std::fs::canonicalize(&path).unwrap_or(path)
                });
                Some(Owner {
                    program,
                    id: node.base.id,
                    worktree,
                })
            })
            .collect()
    }

    pub(crate) async fn mac_load(
        &self,
        _conn: &mut Conn,
        _params: (),
    ) -> Result<Option<contracts::project::MacLoad>, RpcError> {
        Ok(self.resources.mac_load())
    }

    pub(crate) async fn agent_loads(
        &self,
        _conn: &mut Conn,
        _params: (),
    ) -> Result<Vec<ResourcesChangedEvent>, RpcError> {
        Ok(self.resources.all_loads())
    }

    pub(crate) fn resources_changed(&self, id: String) -> contracts::EventData {
        let load = self.resources.load_of(&id);
        contracts::EventData::AgentResourcesChanged(ResourcesChangedEvent { id, load })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct FakeMachine {
        load: f64,
        cores: usize,
        procs: Vec<Scanned>,
        scans: usize,
        footprint: Option<u64>,
        churn: HashMap<PathBuf, DirCounts>,
        watched: Vec<Vec<PathBuf>>,
    }

    impl Machine for FakeMachine {
        fn read(&mut self) -> Option<(f64, f64)> {
            Some((self.load, self.load))
        }

        fn load(&mut self) -> Option<f64> {
            Some(self.load)
        }

        fn cores(&self) -> usize {
            self.cores
        }

        fn scan(&mut self) -> Vec<Scanned> {
            self.scans += 1;
            self.procs.clone()
        }

        fn footprint(&mut self, _pid: u32) -> Option<u64> {
            self.footprint
        }

        fn churn(&mut self, worktrees: &[&Path]) -> HashMap<PathBuf, DirCounts> {
            self.watched
                .push(worktrees.iter().map(|w| w.to_path_buf()).collect());
            self.churn.clone()
        }

        fn forget(&mut self) {}
    }

    fn attribute(procs: &[Scanned], owners: &[Owner]) -> HashMap<String, AgentLoad> {
        loads_of(&charge(procs, owners))
    }

    fn proc(pid: u32, parent: u32, name: &str, cores: f64) -> Scanned {
        Scanned {
            pid,
            parent: Some(parent),
            name: name.to_owned(),
            cores,
            written_per_sec: 0,
            mark: None,
            cwd: None,
        }
    }

    fn owner(id: &str, program: Option<u32>, worktree: Option<&str>) -> Owner {
        Owner {
            id: id.to_owned(),
            program,
            worktree: worktree.map(PathBuf::from),
        }
    }

    #[test]
    fn re10700_a_calm_mac_is_not_scanned_and_marks_no_agent() {
        let mut machine = FakeMachine {
            load: 16.0,
            cores: 16,
            procs: vec![proc(10, 1, "oxlint", 8.0)],
            scans: 0,
            footprint: None,
            churn: HashMap::new(),
            watched: Vec::new(),
        };
        let mut asked = false;
        let calm = loads(&mut machine, || {
            asked = true;
            vec![owner("a", Some(10), None)]
        });
        assert!(calm.is_empty());
        assert_eq!(machine.scans, 0);
        assert!(!asked);

        machine.load = 16.1;
        let busy = loads(&mut machine, || vec![owner("a", Some(10), None)]);
        assert_eq!(machine.scans, 1);
        assert_eq!(busy["a"].level, LoadLevel::Heavy);

        machine.procs = vec![proc(10, 1, "sh", 0.1)];
        assert!(loads(&mut machine, || unreachable!("models_list_late_db_read")).is_empty());
    }

    #[test]
    fn re10700_tree_marker_and_sole_worktree_charge_their_agent() {
        let procs = vec![
            proc(10, 1, "claude", 0.2),
            proc(11, 10, "sh", 0.0),
            proc(12, 11, "oxlint", 1.4),
            Scanned {
                mark: Some("b".into()),
                ..proc(20, 1, "vite", 0.6)
            },
            Scanned {
                cwd: Some("/w/c/src".into()),
                ..proc(30, 1, "git", 0.7)
            },
            Scanned {
                cwd: Some("/w/shared".into()),
                ..proc(40, 1, "cargo", 3.0)
            },
            Scanned {
                mark: Some("gone".into()),
                ..proc(50, 1, "opencode", 2.0)
            },
            proc(60, 1, "fseventsd", 4.0),
        ];
        let owners = [
            owner("a", Some(10), Some("/w/shared")),
            owner("b", None, None),
            owner("c", None, Some("/w/c")),
            owner("d", None, Some("/w/shared")),
        ];

        let loads = attribute(&procs, &owners);

        let mut ids: Vec<&str> = loads.keys().map(String::as_str).collect();
        ids.sort_unstable();
        assert_eq!(ids, ["a", "b", "c"]);
        assert_eq!(loads["a"].cores, 1.6);
        assert_eq!(loads["a"].level, LoadLevel::High);
        assert_eq!(loads["b"].top[0].name, "vite");
        assert_eq!(loads["c"].top[0].name, "git");
    }

    #[test]
    fn re10700_levels_top_three_and_write_rate() {
        let procs = vec![
            Scanned {
                written_per_sec: 12_345_678,
                ..proc(10, 1, "oxlint", 1.4)
            },
            proc(11, 10, "node", 0.4),
            proc(12, 10, "node", 0.4),
            proc(13, 10, "git", 0.3),
            proc(14, 10, "sh", 0.04),
        ];
        let heavy = attribute(&procs, &[owner("a", Some(10), None)]);
        let a = &heavy["a"];
        assert_eq!(a.level, LoadLevel::Heavy);
        assert_eq!(a.cores, 2.5);
        let top: Vec<(&str, f64)> = a.top.iter().map(|p| (p.name.as_str(), p.cores)).collect();
        assert_eq!(top, [("oxlint", 1.4), ("node", 0.8), ("git", 0.3)]);
        assert_eq!(a.written_bytes_per_sec, 12_300_000);

        let calm = attribute(
            &procs[1..3],
            &[owner("a", Some(11), None), owner("b", Some(12), None)],
        );
        assert!(calm.is_empty(), "0.4 core is under High");
        let high = attribute(&procs[..1], &[owner("a", Some(10), None)]);
        assert_eq!(high["a"].level, LoadLevel::High);
    }

    fn hot_mac(footprint: u64, churn: &[(&str, &[(&str, u64)])]) -> FakeMachine {
        FakeMachine {
            load: 20.0,
            cores: 16,
            procs: vec![proc(60, 1, "fseventsd", 0.3)],
            scans: 0,
            footprint: Some(footprint),
            churn: churn
                .iter()
                .map(|(root, dirs)| {
                    (
                        PathBuf::from(root),
                        dirs.iter().map(|(f, n)| ((*f).to_owned(), *n)).collect(),
                    )
                })
                .collect(),
            watched: Vec::new(),
        }
    }

    #[test]
    fn re10701_a_hot_fseventsd_blames_the_worktree_with_most_changed_dirs_and_names_them() {
        let mut machine = hot_mac(
            81_234_567_890,
            &[
                (
                    "/w/a",
                    &[
                        ("target/", 90),
                        ("node_modules/", 40),
                        ("src/", 3),
                        (".git/", 1),
                    ],
                ),
                ("/w/b", &[("target/", 100)]),
                ("/w/shared", &[("target/", 900)]),
            ],
        );
        machine.procs.push(proc(10, 1, "claude", 0.2));
        let owners = || {
            vec![
                owner("a", Some(10), Some("/w/a")),
                owner("b", None, Some("/w/b")),
                owner("c", None, Some("/w/shared")),
                owner("d", None, Some("/w/shared")),
            ]
        };

        let found = loads(&mut machine, owners);

        assert_eq!(found.keys().map(String::as_str).collect::<Vec<_>>(), ["a"]);
        let blame = found["a"].fseventsd.as_ref().expect("a is blamed");
        assert_eq!(blame.memory_bytes, 81_200_000_000);
        assert_eq!(blame.cores, 0.3);
        assert_eq!(blame.dirs, ["target/", "node_modules/", "src/"]);
        assert_eq!(found["a"].level, LoadLevel::High);
        assert_eq!(found["a"].cores, 0.2);
        assert_eq!(machine.watched[0].len(), 2);

        let mut quiet = hot_mac(5 << 30, &[]);
        assert!(loads(&mut quiet, owners).is_empty());
    }

    #[test]
    fn re10701_a_cool_fseventsd_or_a_calm_mac_walks_nothing() {
        let counts: &[(&str, &[(&str, u64)])] = &[("/w/a", &[("target/", 90)])];
        let owners = || vec![owner("a", None, Some("/w/a"))];

        let mut cool = hot_mac(1 << 30, counts);
        assert!(loads(&mut cool, owners).is_empty());
        assert!(cool.watched.is_empty());

        let mut busy_cpu = hot_mac(1 << 30, counts);
        busy_cpu.procs[0].cores = 1.4;
        let found = loads(&mut busy_cpu, owners);
        assert_eq!(found["a"].fseventsd.as_ref().map(|b| b.cores), Some(1.4));

        let mut calm = hot_mac(81 << 30, counts);
        calm.load = 16.0;
        assert!(loads(&mut calm, owners).is_empty());
        assert!(calm.watched.is_empty());
    }

    fn tops(footprint: &mut Footprint, from: Instant, periods: u32, sizes: (u64, u64)) -> usize {
        let mut ran = 0;
        for period in 0..periods {
            let read = footprint.read(
                from + FOOTPRINT_EVERY * period,
                || Some(sizes.0),
                || {
                    ran += 1;
                    Some(sizes.1)
                },
            );
            assert!(read.is_some());
        }
        ran
    }

    #[test]
    fn dl11566b_a_small_fseventsd_starts_one_top_in_ten_minutes() {
        let mut footprint = Footprint::default();
        let start = Instant::now();
        assert_eq!(tops(&mut footprint, start, 20, (14 << 20, 46 << 20)), 1);
        let later = start + TOP_AT_LEAST_EVERY;
        assert_eq!(tops(&mut footprint, later, 20, (14 << 20, 46 << 20)), 1);
    }

    #[test]
    fn dl11566b_a_swollen_fseventsd_is_read_by_top_every_period() {
        let start = Instant::now();
        let mut resident = Footprint::default();
        tops(&mut resident, start, 1, (14 << 20, 46 << 20));
        let grown = start + FOOTPRINT_EVERY;
        assert_eq!(tops(&mut resident, grown, 3, (1 << 30, 2 << 30)), 3);
        let mut compressed = Footprint::default();
        assert_eq!(tops(&mut compressed, start, 3, (14 << 20, 2 << 30)), 3);
        assert_eq!(compressed.bytes, Some(2 << 30));
    }

    #[test]
    fn dl11566b_an_already_hot_fseventsd_backs_off_top() {
        let start = Instant::now();
        let mut hot = Footprint::default();
        assert_eq!(tops(&mut hot, start, 10, (14 << 20, 81 << 30)), 1);
        assert_eq!(hot.bytes, Some(81 << 30));
        let later = start + FOOTPRINT_HOT_EVERY;
        assert_eq!(tops(&mut hot, later, 10, (14 << 20, 5 << 30)), 1);
        assert_eq!(hot.bytes, Some(5 << 30));
    }

    #[test]
    fn dl11566b_shared_cache_runs_top_once_across_readers() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("fseventsd.json");
        let now_secs = 1_700_000_000;
        let mut runs = 0;

        let first = shared_top(&cache, 60, now_secs, FOOTPRINT_EVERY, || {
            runs += 1;
            Some(2 << 30)
        });
        let second = shared_top(&cache, 60, now_secs + 10, FOOTPRINT_EVERY, || {
            runs += 1;
            Some(3 << 30)
        });
        assert_eq!(first, Some(2 << 30));
        assert_eq!(second, Some(2 << 30));
        assert_eq!(runs, 1);

        let refreshed = shared_top(
            &cache,
            60,
            now_secs + FOOTPRINT_EVERY.as_secs(),
            FOOTPRINT_EVERY,
            || {
                runs += 1;
                Some(3 << 30)
            },
        );
        assert_eq!(refreshed, Some(3 << 30));
        assert_eq!(runs, 2);
    }

    #[test]
    fn re10701_top_reads_memory_with_its_unit() {
        assert_eq!(top_memory("MEM\n83G\n"), Some(83 << 30));
        assert_eq!(top_memory("MEM\n512M+\n"), Some(512 << 20));
        assert_eq!(top_memory("MEM\n"), None);
    }

    #[test]
    fn ovl1_agent_loads_lists_every_loading_agent() {
        let sampler = crate::resources::Sampler::default();
        assert!(sampler.all_loads().is_empty());
        let load = contracts::project::AgentLoad {
            level: contracts::project::LoadLevel::High,
            cores: 0.6,
            top: Vec::new(),
            written_bytes_per_sec: 0,
            fseventsd: None,
        };
        sampler.set_loads(HashMap::from([
            ("b".into(), load.clone()),
            ("a".into(), load),
        ]));
        let ids: Vec<String> = sampler.all_loads().into_iter().map(|e| e.id).collect();
        assert_eq!(ids, ["a", "b"]);
    }
}
