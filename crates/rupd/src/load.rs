//! RE10700: which Agent on the Rail loads a busy Mac. Every 5 s the Daemon reads the Mac's
//! 1-minute load average; only while it is above the logical core count does it read the whole
//! process table, once, and charge each process to at most one Agent: one in the Agent's program
//! tree, then one carrying the Agent's marker with this Daemon's socket (AMG6), then one whose
//! working folder lies in a Worktree no other Agent shares.

use std::collections::{HashMap, HashSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Weak};
use std::time::{Duration, Instant};

use agents::guard::marks::{Mark, Marks};
use contracts::project::{AgentLoad, LoadLevel, LoadProgram, ResourcesChangedEvent};

use crate::Daemon;

const READ_EVERY: Duration = Duration::from_secs(5);
/// Cores from which an Agent's load shows as `High`.
const HIGH_CORES: f64 = 0.5;
/// Cores from which an Agent's load shows as `Heavy`.
const HEAVY_CORES: f64 = 2.0;
/// Program names an Agent's load names.
const TOP: usize = 3;
/// Write rates are kept to this many bytes, so a push follows a change the App can show.
const WRITE_STEP: u64 = 100_000;

/// One Agent on the Rail as the attribution sees it.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Owner {
    pub(crate) id: String,
    /// The pid of its program while it runs.
    pub(crate) program: Option<u32>,
    pub(crate) worktree: Option<PathBuf>,
}

/// One process of a full scan, with its use since the previous scan.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Scanned {
    pub(crate) pid: u32,
    pub(crate) parent: Option<u32>,
    pub(crate) name: String,
    pub(crate) cores: f64,
    pub(crate) written_per_sec: u64,
    /// The Agent its environment names with this Daemon's socket.
    pub(crate) mark: Option<String>,
    pub(crate) cwd: Option<PathBuf>,
}

/// The Mac as the load watch reads it.
pub(crate) trait Machine: Send {
    /// The 1-minute load average, `None` when the system does not say.
    fn load(&mut self) -> Option<f64>;
    /// Logical cores.
    fn cores(&self) -> usize;
    /// Every process, each with its use since the previous scan (none on the first).
    fn scan(&mut self) -> Vec<Scanned>;
    /// Drop what the previous scan kept, so a calm Mac holds no process table.
    fn forget(&mut self);
}

/// The Agents loading a busy Mac. While the load average is at or under the core count it is
/// empty, and `machine` is neither scanned nor `owners` asked.
pub(crate) fn loads(
    machine: &mut dyn Machine,
    owners: impl FnOnce() -> Vec<Owner>,
) -> HashMap<String, AgentLoad> {
    let cores = machine.cores() as f64;
    if !machine.load().is_some_and(|load| load > cores) {
        machine.forget();
        return HashMap::new();
    }
    attribute(&machine.scan(), &owners())
}

/// Each Agent's load from one scan; an Agent under `HIGH_CORES` has none.
pub(crate) fn attribute(procs: &[Scanned], owners: &[Owner]) -> HashMap<String, AgentLoad> {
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
        .into_iter()
        .filter_map(|(id, procs)| Some((id.to_owned(), load_of(&procs)?)))
        .collect()
}

/// The Worktrees exactly one of `owners` has, with that owner's id.
fn sole_worktrees(owners: &[Owner]) -> Vec<(&Path, &str)> {
    let mut sharers: HashMap<&Path, Vec<&str>> = HashMap::new();
    for owner in owners {
        if let Some(worktree) = &owner.worktree {
            sharers.entry(worktree).or_default().push(&owner.id);
        }
    }
    sharers.into_iter()
        .filter_map(|(worktree, ids)| match ids.as_slice() {
            [id] => Some((worktree, *id)),
            _ => None,
        })
        .collect()
}

fn tenths(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

fn load_of(procs: &[&Scanned]) -> Option<AgentLoad> {
    let cores: f64 = procs.iter().map(|p| p.cores).sum();
    let level = if cores >= HEAVY_CORES {
        LoadLevel::Heavy
    } else if cores >= HIGH_CORES {
        LoadLevel::High
    } else {
        return None;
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
    Some(AgentLoad {
        level,
        cores: tenths(cores),
        top,
        written_bytes_per_sec: written / WRITE_STEP * WRITE_STEP,
    })
}

/// The real Mac: `sysinfo` for the load average and the process table, the memory guard's
/// `Marks` for environments, each read once per process.
struct LiveMachine {
    system: sysinfo::System,
    sockets: Vec<OsString>,
    marks: Marks,
    scanned: Option<Instant>,
}

impl LiveMachine {
    fn new(sockets: Vec<OsString>) -> Self {
        Self {
            system: sysinfo::System::new(),
            marks: Marks::new(sockets.clone()),
            sockets,
            scanned: None,
        }
    }
}

impl Machine for LiveMachine {
    fn load(&mut self) -> Option<f64> {
        Some(sysinfo::System::load_average().one).filter(|load| *load >= 0.0)
    }

    fn cores(&self) -> usize {
        std::thread::available_parallelism().map_or(1, usize::from)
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
                let mark = match self
                    .marks
                    .mark(pid, p.start_time(), || p.environ().to_vec())
                {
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

    fn forget(&mut self) {
        if self.scanned.take().is_some() {
            *self = Self::new(std::mem::take(&mut self.sockets));
        }
    }
}

impl Daemon {
    /// RE10700: read the Mac's load every `READ_EVERY` on a thread of its own, and push
    /// `agent.resourcesChanged` for each Agent whose Mac load moved. `retained` are the sockets
    /// this Daemon also answers on (AMG6).
    pub fn start_mac_load(self: &Arc<Self>, retained: &[PathBuf]) -> std::io::Result<()> {
        let daemon = Arc::downgrade(self);
        let mut machine = LiveMachine::new(crate::memory_guard::own_sockets(retained)?);
        std::thread::Builder::new()
            .name("mac-load".into())
            .spawn(move || {
                loop {
                    std::thread::sleep(READ_EVERY);
                    let Some(daemon) = Weak::upgrade(&daemon) else {
                        break;
                    };
                    let now = loads(&mut machine, || daemon.load_owners());
                    for id in daemon.resources.set_loads(now) {
                        daemon
                            .bus
                            .emit(contracts::Actor::daemon(), daemon.resources_changed(id));
                    }
                }
            })?;
        Ok(())
    }

    /// RE10700: every node on the Rail, with its running program and its Worktree as the
    /// file system names it.
    fn load_owners(&self) -> Vec<Owner> {
        let programs: HashMap<String, u32> = self.agents.running_programs().into_iter().collect();
        let Ok(nodes) = self.rail.tree() else {
            return Vec::new();
        };
        nodes
            .into_iter()
            .map(|node| {
                let worktree = node.worktree().map(|w| {
                    let path = PathBuf::from(w.path);
                    std::fs::canonicalize(&path).unwrap_or(path)
                });
                Owner {
                    program: programs.get(&node.base.id).copied(),
                    id: node.base.id,
                    worktree,
                }
            })
            .collect()
    }

    /// RE9023, RE10700: the push that `id`'s Resource use moved, with its Mac load now.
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
    }

    impl Machine for FakeMachine {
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

        fn forget(&mut self) {}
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
    }

    #[test]
    fn re10700_tree_marker_and_sole_worktree_charge_their_agent() {
        let procs = vec![
            // a's program and a grandchild, deep in its tree.
            proc(10, 1, "claude", 0.2),
            proc(11, 10, "sh", 0.0),
            proc(12, 11, "oxlint", 1.4),
            // An orphan that kept b's marker.
            Scanned {
                mark: Some("b".into()),
                ..proc(20, 1, "vite", 0.6)
            },
            // c is stopped: a process working in its own Worktree.
            Scanned {
                cwd: Some("/w/c/src".into()),
                ..proc(30, 1, "git", 0.7)
            },
            // A Worktree two Agents share charges neither.
            Scanned {
                cwd: Some("/w/shared".into()),
                ..proc(40, 1, "cargo", 3.0)
            },
            // A marker of an Agent not on the Rail, and a system process.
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
}
