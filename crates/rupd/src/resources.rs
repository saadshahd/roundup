//! D8, RE9023, RE9131, RE9260: an Agent's Resource use. Memory and CPU are read from the
//! operating system only over the asked Agent's own process tree, never the whole process table;
//! disk is the size of the Agent's Worktree. Nothing is sent to an Agent.

use parking_lot::Mutex;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use contracts::project::{AgentLoad, AgentResources};

/// Two calls this close share one sample.
const SHARE: Duration = Duration::from_secs(1);
/// A Worktree's size is walked again no sooner than this.
const DISK_TTL: Duration = Duration::from_secs(30);
/// How long a call waits for the walks it started.
const WALK_WAIT: Duration = Duration::from_secs(1);
/// CPU history for an Agent not sampled in this long is dropped to keep memory bounded.
const CPU_TTL: Duration = Duration::from_secs(600);
/// Steady-state cap on cached `sysinfo::System` entries before resetting the table.
const SYSINFO_CAP: usize = 256;

/// One program in an Agent's tree.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct Proc {
    pub(crate) pid: u32,
    pub(crate) rss_bytes: u64,
    pub(crate) cpu_secs: f64,
}

/// RE9260: how the sampler walks an Agent's process tree: one pid at a time, never the whole
/// machine.
pub(crate) trait ProcTable: Send + Sync {
    /// The pids whose parent is `pid`.
    fn children(&self, pid: u32) -> Vec<u32>;
    /// Memory and CPU of `pid`, or `None` when it has exited.
    fn proc(&self, pid: u32) -> Option<Proc>;
}

#[cfg(target_vendor = "apple")]
fn children_of(pid: u32) -> Vec<u32> {
    use libproc::processes::{ProcFilter, pids_by_type};
    pids_by_type(ProcFilter::ByParentProcess { ppid: pid }).unwrap_or_default()
}

#[cfg(not(target_vendor = "apple"))]
fn children_of(pid: u32) -> Vec<u32> {
    let Ok(tasks) = std::fs::read_dir(format!("/proc/{pid}/task")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in tasks.flatten() {
        let Ok(text) = std::fs::read_to_string(entry.path().join("children")) else {
            continue;
        };
        out.extend(
            text.split_whitespace()
                .filter_map(|w| w.parse::<u32>().ok()),
        );
    }
    out
}

/// Reads only the asked pids via `sysinfo` and their children via `children_of`, starting no
/// process and never scanning unrelated pids.
#[derive(Default)]
struct LiveTable {
    system: Mutex<sysinfo::System>,
}

impl ProcTable for LiveTable {
    fn children(&self, pid: u32) -> Vec<u32> {
        children_of(pid)
    }

    fn proc(&self, pid: u32) -> Option<Proc> {
        let mut system = self.system.lock();
        if system.processes().len() > SYSINFO_CAP {
            *system = sysinfo::System::new();
        }
        let id = sysinfo::Pid::from_u32(pid);
        system.refresh_processes_specifics(
            sysinfo::ProcessesToUpdate::Some(&[id]),
            true,
            sysinfo::ProcessRefreshKind::nothing()
                .with_memory()
                .with_cpu(),
        );
        let process = system.process(id)?;
        // Linux lists each thread as a process sharing its process's RSS; counting them
        // would charge one Agent's memory once per thread.
        if process.thread_kind().is_some() {
            return None;
        }
        Some(Proc {
            pid,
            rss_bytes: process.memory(),
            cpu_secs: process.accumulated_cpu_time() as f64 / 1000.0,
        })
    }
}

/// What the tree below `root` (itself included, however deep) holds: its programs, their
/// resident memory in total, and each one's CPU seconds so far. Nothing outside the tree is
/// asked for.
fn tree(table: &dyn ProcTable, root: u32) -> (Vec<Proc>, u64) {
    let mut seen: HashSet<u32> = HashSet::new();
    let mut todo = vec![root];
    let mut found = Vec::new();
    while let Some(pid) = todo.pop() {
        if !seen.insert(pid) {
            continue;
        }
        if let Some(proc) = table.proc(pid) {
            todo.extend(table.children(pid));
            found.push(proc);
        }
    }
    let memory = found.iter().map(|p| p.rss_bytes).sum();
    (found, memory)
}

/// Percent of one core the `members` used over `elapsed` seconds. A program the previous sample
/// did not hold counts what it has used in all, when the Agent itself was there; with no earlier
/// sample of the Agent (`before` is `None`) the reading is 0.
fn cpu_percent(members: &[Proc], before: Option<&HashMap<u32, f64>>, elapsed: f64) -> f64 {
    let Some(before) = before else {
        return 0.0;
    };
    if elapsed <= 0.0 {
        return 0.0;
    }
    let used: f64 = members
        .iter()
        .map(|p| (p.cpu_secs - before.get(&p.pid).copied().unwrap_or(0.0)).max(0.0))
        .sum();
    used / elapsed * 100.0
}

/// The size of the files under `root`, symlinks not followed; `None` when `root` is not there.
pub(crate) fn dir_size(root: &Path) -> Option<u64> {
    std::fs::symlink_metadata(root).ok()?;
    let mut total = 0;
    let mut pending = vec![root.to_path_buf()];
    while let Some(dir) = pending.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let Ok(meta) = entry.metadata() else { continue };
            if meta.is_dir() {
                pending.push(entry.path());
            } else {
                total += meta.len();
            }
        }
    }
    Some(total)
}

#[derive(Default)]
struct Disk {
    bytes: Option<u64>,
    walked: Option<Instant>,
    walking: bool,
}

struct AgentCpu {
    at: tokio::time::Instant,
    pids: HashMap<u32, f64>,
}

#[derive(Default)]
struct State {
    at: Option<tokio::time::Instant>,
    last: Option<Resources>,
    /// CPU seconds of each program in an Agent's tree at its previous sample.
    cpu: HashMap<String, AgentCpu>,
    /// The Agents whose Worktree the last sample walked.
    walked: HashSet<String>,
}

/// The Agents of one sample.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Resources {
    pub(crate) agents: Vec<AgentResources>,
}

/// How a sample reads each Worktree's disk (RE9023a).
#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum DiskRead<'a> {
    /// Start a walk of this Agent's Worktree when not walked in the last 30 s and wait for it;
    /// every other Worktree is as last walked.
    Walk(&'a str),
    /// Report each Worktree as last walked, `None` when never; start no walk.
    AsWalked,
}

type Seen = (u64, u64, Option<u64>);

type Walk = Arc<dyn Fn(&Path) -> Option<u64> + Send + Sync>;

pub(crate) struct Sampler {
    state: tokio::sync::Mutex<State>,
    disks: Arc<Mutex<HashMap<PathBuf, Disk>>>,
    walk: Walk,
    walked: Arc<tokio::sync::Notify>,
    procs: Arc<dyn ProcTable>,
    /// RE9023: each Agent's numbers as last seen by `changed`.
    seen: Mutex<HashMap<String, Seen>>,
    /// RE10700: the Agents loading a busy Mac, as last read.
    loads: Mutex<HashMap<String, AgentLoad>>,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            state: Default::default(),
            disks: Default::default(),
            walk: Arc::new(dir_size),
            walked: Default::default(),
            procs: Arc::new(LiveTable::default()),
            seen: Default::default(),
            loads: Default::default(),
        }
    }
}

impl Sampler {
    #[cfg(test)]
    pub(crate) fn with_procs(procs: Arc<dyn ProcTable>) -> Self {
        Self {
            procs,
            ..Self::default()
        }
    }

    /// RE9023: remember `agent`'s numbers as last seen without erasing other Agents' seen state.
    pub(crate) fn record(&self, agent: &AgentResources) {
        let cpu = (agent.cpu_percent * 10.0).round() as u64;
        self.seen.lock().insert(
            agent.id.clone(),
            (agent.memory_bytes, cpu, agent.disk_bytes),
        );
    }

    /// RE9023: the Agents of `now` whose memory, CPU or disk differ from those last seen for
    /// them, or that were not seen; `now` becomes the last seen. CPU compares at one decimal.
    pub(crate) fn changed(&self, now: &Resources) -> Vec<String> {
        let mut seen = self.seen.lock();
        let next: HashMap<String, (u64, u64, Option<u64>)> = now
            .agents
            .iter()
            .map(|a| {
                let cpu = (a.cpu_percent * 10.0).round() as u64;
                (a.id.clone(), (a.memory_bytes, cpu, a.disk_bytes))
            })
            .collect();
        let moved = now
            .agents
            .iter()
            .filter(|a| seen.get(&a.id) != next.get(&a.id))
            .map(|a| a.id.clone())
            .collect();
        *seen = next;
        moved
    }

    /// RE10700: `id`'s Mac load as last read, `None` when it has none.
    pub(crate) fn load_of(&self, id: &str) -> Option<AgentLoad> {
        self.loads.lock().get(id).cloned()
    }

    /// RE10700: keep `now` as the Agents' Mac loads; answers the Agents whose load differs from
    /// the one kept before, a load gone included.
    pub(crate) fn set_loads(&self, now: HashMap<String, AgentLoad>) -> Vec<String> {
        let mut loads = self.loads.lock();
        let mut moved: Vec<String> = loads
            .keys()
            .chain(now.keys())
            .filter(|id| loads.get(*id) != now.get(*id))
            .cloned()
            .collect::<HashSet<_>>()
            .into_iter()
            .collect();
        moved.sort_unstable();
        *loads = now;
        moved
    }

    /// The Resource use of `running` (Agent id and program pid) with `worktrees` (Agent id and
    /// Worktree path). A call within a second of the last returns the last one's numbers when
    /// every asked Agent is already there, with the walks `disk` asks for started when that last
    /// call started none (RE9023a). Reads only the trees of `running` (RE9260).
    pub(crate) async fn sample(
        &self,
        running: &[(String, u32)],
        worktrees: &HashMap<String, PathBuf>,
        disk: DiskRead<'_>,
    ) -> Resources {
        let mut state = self.state.lock().await;
        let walked = match disk {
            DiskRead::Walk(id) => Some(id),
            DiskRead::AsWalked => None,
        };
        if let (Some(at), Some(last)) = (state.at, state.last.clone())
            && at.elapsed() < SHARE
            && running
                .iter()
                .all(|(id, _)| last.agents.iter().any(|agent| agent.id == *id))
        {
            let Some(id) = walked.filter(|id| !state.walked.contains(*id)) else {
                return last;
            };
            let paths = worktrees.get(id).into_iter().collect::<Vec<_>>();
            let result = with_disk(last, worktrees, &self.sizes(&paths).await);
            state.walked.insert(id.to_owned());
            state.last = Some(result.clone());
            return result;
        }
        let now = tokio::time::Instant::now();
        let mut rows: Vec<(String, u64, f64)> = Vec::new();
        for (id, pid) in running {
            let (members, memory) = tree(&*self.procs, *pid);
            let (before, elapsed) = match state.cpu.get(id) {
                Some(prev) => (Some(&prev.pids), now.duration_since(prev.at).as_secs_f64()),
                None => (None, 0.0),
            };
            let percent = cpu_percent(&members, before, elapsed);
            let pids = members.iter().map(|p| (p.pid, p.cpu_secs)).collect();
            state.cpu.insert(id.clone(), AgentCpu { at: now, pids });
            rows.push((id.clone(), memory, percent));
        }
        state.cpu.retain(|id, entry| {
            running.iter().any(|(live, _)| live == id) || now.duration_since(entry.at) < CPU_TTL
        });
        let paths: Vec<&PathBuf> = running
            .iter()
            .filter_map(|(id, _)| worktrees.get(id))
            .collect();
        // OC8711f: a result is kept for a Worktree only while it exists.
        self.disks
            .lock()
            .retain(|path, _| worktrees.values().any(|live| live == path));
        let mut sizes = self.last_sizes(&paths);
        if let Some(path) = walked.and_then(|id| worktrees.get(id)) {
            sizes.extend(self.sizes(&[path]).await);
        }
        let agents: Vec<AgentResources> = rows
            .into_iter()
            .map(|(id, memory_bytes, cpu_percent)| AgentResources {
                id,
                memory_bytes,
                cpu_percent,
                disk_bytes: None,
            })
            .collect();
        let result = with_disk(Resources { agents }, worktrees, &sizes);
        state.walked = walked.map(str::to_owned).into_iter().collect();
        state.at = Some(now);
        state.last = Some(result.clone());
        result
    }

    /// The size of each of `paths`: a walk is started for one not walked in the last 30 s, and
    /// waited for up to a second; a size not ready is the last one, or `None`.
    async fn sizes(&self, paths: &[&PathBuf]) -> HashMap<PathBuf, Option<u64>> {
        for path in paths {
            let mut disks = self.disks.lock();
            let disk = disks.entry((*path).clone()).or_default();
            let stale = disk.walked.is_none_or(|at| at.elapsed() >= DISK_TTL);
            if stale && !disk.walking {
                disk.walking = true;
                let (disks, path, walk, walked) = (
                    Arc::clone(&self.disks),
                    (*path).clone(),
                    Arc::clone(&self.walk),
                    Arc::clone(&self.walked),
                );
                std::thread::spawn(move || {
                    let bytes = walk(&path);
                    let mut disks = disks.lock();
                    if let Some(disk) = disks.get_mut(&path) {
                        disk.bytes = bytes;
                        disk.walked = Some(Instant::now());
                        disk.walking = false;
                    }
                    drop(disks);
                    walked.notify_waiters();
                });
            }
        }
        let deadline = tokio::time::Instant::now() + WALK_WAIT;
        loop {
            // Register before reading the predicate so completion cannot miss this waiter.
            let walked = self.walked.notified();
            let done = {
                let disks = self.disks.lock();
                paths
                    .iter()
                    .all(|path| disks.get(*path).is_none_or(|d| !d.walking))
            };
            if done || tokio::time::timeout_at(deadline, walked).await.is_err() {
                break;
            }
        }
        self.last_sizes(paths)
    }

    /// The size of each of `paths` as last walked: `None` for one never walked or not on disk.
    fn last_sizes(&self, paths: &[&PathBuf]) -> HashMap<PathBuf, Option<u64>> {
        let disks = self.disks.lock();
        paths
            .iter()
            .map(|path| {
                // A Worktree no longer on disk reads `None` whatever was walked before.
                let size = disks
                    .get(*path)
                    .and_then(|d| d.bytes)
                    .filter(|_| path.exists());
                ((*path).clone(), size)
            })
            .collect()
    }
}

/// `result` with the disk of each Agent whose Worktree `sizes` holds.
fn with_disk(
    mut result: Resources,
    worktrees: &HashMap<String, PathBuf>,
    sizes: &HashMap<PathBuf, Option<u64>>,
) -> Resources {
    for agent in &mut result.agents {
        if let Some(size) = worktrees.get(&agent.id).and_then(|path| sizes.get(path)) {
            agent.disk_bytes = *size;
        }
    }
    result
}

#[cfg(test)]
pub(crate) struct FakeTable {
    procs: Mutex<HashMap<u32, (u32, Proc)>>,
    asked: Mutex<HashSet<u32>>,
}

#[cfg(test)]
impl FakeTable {
    pub(crate) fn new(entries: &[(u32, u32, u64, f64)]) -> Self {
        let procs = entries
            .iter()
            .map(|&(pid, ppid, rss_bytes, cpu_secs)| {
                (
                    pid,
                    (
                        ppid,
                        Proc {
                            pid,
                            rss_bytes,
                            cpu_secs,
                        },
                    ),
                )
            })
            .collect();
        Self {
            procs: Mutex::new(procs),
            asked: Mutex::new(HashSet::new()),
        }
    }

    pub(crate) fn set(&self, pid: u32, ppid: u32, rss_bytes: u64, cpu_secs: f64) {
        self.procs.lock().insert(
            pid,
            (
                ppid,
                Proc {
                    pid,
                    rss_bytes,
                    cpu_secs,
                },
            ),
        );
    }

    pub(crate) fn remove(&self, pid: u32) {
        self.procs.lock().remove(&pid);
    }

    pub(crate) fn asked(&self) -> HashSet<u32> {
        self.asked.lock().clone()
    }

    pub(crate) fn clear_asked(&self) {
        self.asked.lock().clear();
    }
}

#[cfg(test)]
impl ProcTable for FakeTable {
    fn children(&self, pid: u32) -> Vec<u32> {
        self.asked.lock().insert(pid);
        let mut out: Vec<u32> = self
            .procs
            .lock()
            .iter()
            .filter_map(|(&child, &(ppid, _))| (ppid == pid).then_some(child))
            .collect();
        out.sort_unstable();
        out
    }

    fn proc(&self, pid: u32) -> Option<Proc> {
        self.asked.lock().insert(pid);
        self.procs.lock().get(&pid).map(|(_, proc)| proc.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn d8_memory_and_cpu_sum_the_whole_tree() {
        let table = FakeTable::new(&[
            (1, 0, 900, 9.0),
            (10, 1, 100, 1.0),
            (11, 10, 50, 2.0),
            (12, 11, 25, 3.0),
            (20, 1, 700, 7.0),
        ]);
        let (members, memory) = tree(&table, 10);

        assert_eq!(memory, 175);
        assert_eq!(
            members.iter().map(|p| p.pid).collect::<Vec<_>>(),
            [10, 11, 12]
        );
        let before = HashMap::from([(10, 0.5), (11, 1.0), (12, 2.0)]);
        // 0.5 + 1.0 + 1.0 seconds of CPU over 2 s.
        assert_eq!(cpu_percent(&members, Some(&before), 2.0), 125.0);
    }

    #[test]
    fn d8_a_child_that_exits_leaves_the_sum() {
        let table = FakeTable::new(&[(10, 1, 100, 1.0), (11, 10, 50, 2.0)]);
        assert_eq!(tree(&table, 10).1, 150);
        table.remove(11);
        assert_eq!(tree(&table, 10).1, 100);
    }

    #[test]
    fn d8_the_first_cpu_reading_is_zero() {
        let table = FakeTable::new(&[(10, 1, 100, 5.0)]);
        let (members, _) = tree(&table, 10);

        assert_eq!(cpu_percent(&members, None, 1.0), 0.0);
        // A program started since the last sample counts all it has used.
        assert_eq!(cpu_percent(&members, Some(&HashMap::new()), 10.0), 50.0);
    }

    #[test]
    fn d8_disk_is_the_worktrees_size_and_null_without_one() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::create_dir(dir.path().join("sub")).unwrap();
        std::fs::write(dir.path().join("a"), [0u8; 100]).unwrap();
        std::fs::write(dir.path().join("sub/b"), [0u8; 23]).unwrap();

        assert_eq!(dir_size(dir.path()), Some(123));
        assert_eq!(dir_size(&dir.path().join("gone")), None);
    }

    #[tokio::test]
    async fn d8_a_disk_size_is_cached_for_30_s_and_a_missing_worktree_reads_null() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a"), [0u8; 10]).unwrap();
        let sampler = Sampler::default();
        let path = dir.path().to_path_buf();

        assert_eq!(sampler.sizes(&[&path]).await[&path], Some(10));
        std::fs::write(dir.path().join("b"), [0u8; 5]).unwrap();
        assert_eq!(sampler.sizes(&[&path]).await[&path], Some(10));
        // Advance only the cache's stored completion time: expire it at D8's 30 s boundary.
        sampler.disks.lock().get_mut(&path).unwrap().walked =
            Some(Instant::now() - Duration::from_secs(30));
        assert_eq!(sampler.sizes(&[&path]).await[&path], Some(15));
        drop(dir);
        assert_eq!(sampler.sizes(&[&path]).await[&path], None);
    }

    #[tokio::test]
    async fn oc8711f_a_removed_worktrees_disk_size_is_dropped() {
        let root = tempfile::tempdir().unwrap();
        let me = std::process::id();
        let sampler = Sampler::default();
        let kept = root.path().join("kept");
        std::fs::create_dir(&kept).unwrap();
        for n in 0..200 {
            let gone = root.path().join(format!("w{n}"));
            std::fs::create_dir(&gone).unwrap();
            let running = [("kept".to_owned(), me), ("gone".to_owned(), me)];
            let both = HashMap::from([
                ("kept".to_owned(), kept.clone()),
                ("gone".to_owned(), gone.clone()),
            ]);
            sampler
                .sample(&running, &both, DiskRead::Walk("gone"))
                .await;
            assert!(sampler.disks.lock().contains_key(&gone));
            let only = HashMap::from([("kept".to_owned(), kept.clone())]);
            sampler.state.lock().await.at =
                Some(tokio::time::Instant::now() - Duration::from_secs(1));
            sampler
                .sample(&running[..1], &only, DiskRead::Walk("kept"))
                .await;
            assert!(!sampler.disks.lock().contains_key(&gone));
            sampler.state.lock().await.at =
                Some(tokio::time::Instant::now() - Duration::from_secs(1));
        }
        assert_eq!(sampler.disks.lock().len(), 1);
    }

    #[test]
    fn re9023_the_daemon_pushes_only_on_a_change() {
        let at = |memory_bytes, cpu_percent, disk_bytes| Resources {
            agents: vec![AgentResources {
                id: "a1".into(),
                memory_bytes,
                cpu_percent,
                disk_bytes,
            }],
        };
        let sampler = Sampler::default();

        assert_eq!(sampler.changed(&at(100, 1.0, Some(5))), ["a1"]);
        assert!(sampler.changed(&at(100, 1.0, Some(5))).is_empty());
        assert_eq!(sampler.changed(&at(200, 1.0, Some(5))), ["a1"]);
        assert_eq!(sampler.changed(&at(200, 1.0, Some(6))), ["a1"]);
        assert_eq!(sampler.changed(&at(200, 2.5, Some(6))), ["a1"]);
        assert!(sampler.changed(&at(200, 2.5, Some(6))).is_empty());
    }

    #[test]
    fn re10700_a_moved_or_gone_load_is_pushed_once() {
        let load = |cores| contracts::project::AgentLoad {
            level: contracts::project::LoadLevel::High,
            cores,
            top: Vec::new(),
            written_bytes_per_sec: 0,
        };
        let sampler = Sampler::default();

        assert_eq!(
            sampler.set_loads(HashMap::from([
                ("a".into(), load(0.6)),
                ("b".into(), load(0.7))
            ])),
            ["a", "b"]
        );
        assert!(
            sampler
                .set_loads(HashMap::from([
                    ("a".into(), load(0.6)),
                    ("b".into(), load(0.7))
                ]))
                .is_empty()
        );
        assert_eq!(
            sampler.set_loads(HashMap::from([("a".into(), load(0.9))])),
            ["a", "b"]
        );
        assert_eq!(sampler.load_of("a"), Some(load(0.9)));
        assert_eq!(sampler.load_of("b"), None);
    }

    #[tokio::test]
    async fn d8_a_done_agent_has_no_entry() {
        let me = std::process::id();
        let sampler = Sampler::default();
        let both = [("a1".to_owned(), me), ("a2".to_owned(), me)];
        assert_eq!(
            sampler
                .sample(&both, &HashMap::new(), DiskRead::Walk("a1"))
                .await
                .agents
                .len(),
            2
        );

        // A second later `a2` is done: the caller no longer passes it.
        sampler.state.lock().await.at = Some(tokio::time::Instant::now() - Duration::from_secs(1));
        let got = sampler
            .sample(&both[..1], &HashMap::new(), DiskRead::Walk("a1"))
            .await;
        assert_eq!(
            got.agents.iter().map(|a| a.id.as_str()).collect::<Vec<_>>(),
            ["a1"]
        );
    }

    #[tokio::test]
    async fn d8_a_disk_size_is_cached_for_30_s_and_the_walk_never_holds_the_call_past_1_s() {
        let dir = tempfile::tempdir().unwrap();
        let mut sampler = Sampler::default();
        let cached = dir.path().join("cached");
        let unknown = dir.path().join("unknown");
        std::fs::create_dir(&cached).unwrap();
        std::fs::create_dir(&unknown).unwrap();
        std::fs::write(cached.join("before"), [0; 7]).unwrap();
        assert_eq!(sampler.sizes(&[&cached]).await[&cached], Some(7));
        std::fs::write(cached.join("after"), [0; 2]).unwrap();
        sampler.disks.lock().get_mut(&cached).unwrap().walked =
            Some(Instant::now() - Duration::from_secs(30));

        // Block the actual walk, not the sampler state. Moving it onto the caller must fail
        // this bound too. The finite hold prevents that mutant from stranding the test thread.
        let release = Arc::new((std::sync::Mutex::new(false), std::sync::Condvar::new()));
        let shared = Arc::clone(&release);
        let (entered, arrivals) = std::sync::mpsc::channel();
        sampler.walk = Arc::new(move |path| {
            entered.send(()).unwrap();
            let (lock, ready) = &*shared;
            let _hold = ready
                .wait_timeout_while(lock.lock().unwrap(), Duration::from_secs(3), |released| {
                    !*released
                })
                .unwrap();
            dir_size(path)
        });
        let start = Instant::now();
        let sizes = tokio::time::timeout(
            Duration::from_millis(1500),
            sampler.sizes(&[&cached, &unknown]),
        )
        .await;
        let elapsed = start.elapsed();
        // Release both real walks even if the caller exceeded its budget.
        *release.0.lock().unwrap() = true;
        release.1.notify_all();
        assert!(elapsed < Duration::from_millis(1500));
        let sizes = sizes.expect("a walk must not hold the call past its budget");
        assert_eq!(arrivals.try_iter().count(), 2);
        assert_eq!(sizes[&cached], Some(7));
        assert_eq!(sizes[&unknown], None);
        let finished = sampler.sizes(&[&cached, &unknown]).await;
        assert_eq!(finished[&cached], Some(9));
        assert_eq!(finished[&unknown], Some(0));
    }

    #[tokio::test]
    async fn d8_two_calls_within_a_second_share_one_sample_and_a_done_agent_has_no_entry() {
        let sampler = Sampler::default();
        let me = std::process::id();
        let running = [("a1".to_owned(), me)];

        let first = sampler
            .sample(&running, &HashMap::new(), DiskRead::Walk("a1"))
            .await;
        let second = sampler
            .sample(&[], &HashMap::new(), DiskRead::Walk("a1"))
            .await;

        assert_eq!(first, second);
        assert_eq!(first.agents[0].id, "a1");
        assert!(first.agents[0].memory_bytes > 0);
        assert_eq!(first.agents[0].cpu_percent, 0.0);
        assert_eq!(first.agents[0].disk_bytes, None);
        let none = Sampler::default()
            .sample(&[], &HashMap::new(), DiskRead::Walk("a1"))
            .await;
        assert!(none.agents.is_empty());
    }

    #[tokio::test]
    async fn re9023a_the_5_s_check_walks_no_worktree_and_project_resources_walks_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().to_path_buf();
        let walks = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let mut sampler = Sampler::default();
        let counted = Arc::clone(&walks);
        sampler.walk = Arc::new(move |_| {
            counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            Some(9)
        });
        sampler.disks.lock().insert(
            path.clone(),
            Disk {
                bytes: Some(5),
                walked: Some(Instant::now() - Duration::from_secs(31)),
                walking: false,
            },
        );
        let running = [("a1".to_owned(), std::process::id())];
        let worktrees = HashMap::from([("a1".to_owned(), path)]);

        let check = sampler
            .sample(&running, &worktrees, DiskRead::AsWalked)
            .await;
        assert_eq!(walks.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(check.agents[0].disk_bytes, Some(5));

        // Within SHARE of the check: the call still starts the stale walk.
        let call = sampler
            .sample(&running, &worktrees, DiskRead::Walk("a1"))
            .await;
        assert_eq!(walks.load(std::sync::atomic::Ordering::SeqCst), 1);
        assert_eq!(call.agents[0].disk_bytes, Some(9));
    }

    #[tokio::test]
    async fn re9131_project_resources_walks_only_the_asked_agent() {
        let dirs: Vec<_> = (0..3).map(|_| tempfile::tempdir().unwrap()).collect();
        let walked = Arc::new(Mutex::new(Vec::<PathBuf>::new()));
        let log = Arc::clone(&walked);
        let sampler = Sampler {
            walk: Arc::new(move |path| {
                log.lock().push(path.to_path_buf());
                Some(9)
            }),
            ..Sampler::default()
        };
        let ids = ["a", "b", "c"];
        let me = std::process::id();
        let running: Vec<_> = ids.iter().map(|id| (id.to_string(), me)).collect();
        let worktrees: HashMap<String, PathBuf> = ids
            .iter()
            .zip(&dirs)
            .map(|(id, dir)| (id.to_string(), dir.path().to_path_buf()))
            .collect();
        for dir in &dirs {
            sampler.disks.lock().insert(
                dir.path().to_path_buf(),
                Disk {
                    bytes: Some(5),
                    walked: Some(Instant::now() - Duration::from_secs(31)),
                    walking: false,
                },
            );
        }

        let check = sampler
            .sample(&running, &worktrees, DiskRead::AsWalked)
            .await;
        assert!(walked.lock().is_empty());
        assert_eq!(check.agents.len(), 3);

        let asked = sampler
            .sample(&running, &worktrees, DiskRead::Walk("a"))
            .await;
        assert_eq!(*walked.lock(), [dirs[0].path().to_path_buf()]);
        let disk = |r: &Resources| r.agents.iter().map(|a| a.disk_bytes).collect::<Vec<_>>();
        assert_eq!(disk(&asked), [Some(9), Some(5), Some(5)]);

        sampler
            .sample(&running, &worktrees, DiskRead::Walk("a"))
            .await;
        assert_eq!(walked.lock().len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn re9260_working_agent_reads_only_its_own_tree() {
        let table = Arc::new(FakeTable::new(&[
            (10, 1, 100, 1.0),
            (11, 10, 50, 2.0),
            (12, 11, 25, 3.0),
            (20, 1, 700, 7.0),
            (21, 20, 300, 4.0),
            (99, 1, 900, 9.0),
            (100, 99, 400, 5.0),
        ]));
        let sampler = Sampler::with_procs(Arc::clone(&table) as Arc<dyn ProcTable>);
        let working = [("a".to_owned(), 10)];

        let first = sampler
            .sample(&working, &HashMap::new(), DiskRead::AsWalked)
            .await;
        assert_eq!(table.asked(), HashSet::from([10, 11, 12]));
        assert_eq!(first.agents.len(), 1);
        assert_eq!(first.agents[0].id, "a");
        assert_eq!(first.agents[0].memory_bytes, 175);
        assert_eq!(first.agents[0].cpu_percent, 0.0);
        assert_eq!(sampler.changed(&first), ["a"]);

        table.clear_asked();
        tokio::time::advance(Duration::from_secs(5)).await;
        // Agent `a`'s child uses 2.5 s of CPU and 80 bytes more memory over 5 s.
        table.set(11, 10, 130, 4.5);

        let second = sampler
            .sample(&working, &HashMap::new(), DiskRead::AsWalked)
            .await;
        assert_eq!(table.asked(), HashSet::from([10, 11, 12]));
        assert_eq!(second.agents[0].memory_bytes, 255);
        assert_eq!(second.agents[0].cpu_percent, 50.0);
        assert_eq!(sampler.changed(&second), ["a"]);
    }
}
