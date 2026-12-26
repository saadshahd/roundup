use std::collections::HashMap;

use crate::Agents;

const MAX_DEPTH: usize = 128;

#[cfg(feature = "test-support")]
static LOOKUPS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "test-support")]
static CLASSIFIED: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(feature = "test-support")]
pub fn classifications() -> usize {
    CLASSIFIED.load(std::sync::atomic::Ordering::Relaxed)
}

#[cfg(feature = "test-support")]
pub fn parent_lookups() -> usize {
    LOOKUPS.load(std::sync::atomic::Ordering::Relaxed)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Environ {
    Unreadable,
    NoMark,
    Marked(String),
}

impl Agents {
    pub fn agent_of_peer(&self, pid: u32) -> Option<String> {
        let running = self.running_programs();
        remember_terminals(&running, &[], &[]);
        let claudes: HashMap<u32, String> =
            running.into_iter().map(|(id, pid)| (pid, id)).collect();
        let environ_of = |pid| marks_of(self.dir.as_path(), pid);
        agent_above(pid, &claudes, environ_of, parent_of, terminal_agent)
    }
}

type MarkKey = (std::path::PathBuf, u32, u64);

static MARKS: std::sync::Mutex<Option<HashMap<MarkKey, Environ>>> = std::sync::Mutex::new(None);

type Cache<K, V> = std::sync::Mutex<Option<HashMap<K, V>>>;

static TERMINALS: Cache<(u32, u64), Option<u64>> = std::sync::Mutex::new(None);

static OWNERS: std::sync::Mutex<Option<HashMap<u64, String>>> = std::sync::Mutex::new(None);

fn once<K: std::hash::Hash + Eq, V: Clone>(
    table: &std::sync::Mutex<Option<HashMap<K, V>>>,
    key: K,
    read: impl FnOnce() -> V,
) -> V {
    let mut seen = table
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let seen = seen.get_or_insert_with(HashMap::new);
    if seen.len() > 4096 {
        seen.clear();
    }
    seen.entry(key).or_insert_with(read).clone()
}

fn marks_of(dir: &std::path::Path, pid: u32) -> Environ {
    let Some(origin) = origin(pid) else {
        return Environ::NoMark;
    };
    once(&MARKS, (dir.to_owned(), pid, origin.started), || {
        let environ = crate::guard::inherited_environ(pid);
        if environ.is_empty() {
            return Environ::Unreadable;
        }
        crate::guard::marks::launched_for(&environ, dir.as_os_str())
            .map_or(Environ::NoMark, |agent| Environ::Marked(agent.to_owned()))
    })
}

fn terminal_of(pid: u32) -> Option<u64> {
    let origin = origin(pid)?;
    once(&TERMINALS, (pid, origin.started), || origin.terminal)
}

pub(crate) fn remember_terminals(running: &[(String, u32)], all: &[u32], known: &[String]) {
    let mut owners = OWNERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let owners = owners.get_or_insert_with(HashMap::new);
    if owners.len() > 4096 {
        owners.clear();
    }
    update_owners(owners, running, all, known, terminal_of);
}

fn update_owners(
    owners: &mut HashMap<u64, String>,
    running: &[(String, u32)],
    all: &[u32],
    known: &[String],
    terminal_of: impl Fn(u32) -> Option<u64>,
) {
    if !known.is_empty() {
        owners.retain(|_, id| known.contains(id));
    }
    for pid in all {
        if running.iter().all(|(_, program)| program != pid)
            && let Some(terminal) = terminal_of(*pid)
        {
            owners.remove(&terminal);
        }
    }
    for (id, pid) in running {
        if let Some(terminal) = terminal_of(*pid) {
            owners.retain(|at, owner| *at == terminal || owner != id);
            owners.insert(terminal, id.clone());
        }
    }
}

fn terminal_agent(pid: u32) -> Option<String> {
    let terminal = terminal_of(pid)?;
    OWNERS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
        .as_ref()?
        .get(&terminal)
        .cloned()
}

pub(crate) fn parent_of(pid: u32) -> Option<u32> {
    #[cfg(feature = "test-support")]
    LOOKUPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let parent = origin(pid)?.parent;
    (parent > 0 && parent != pid).then_some(parent)
}

struct Origin {
    parent: u32,
    started: u64,
    terminal: Option<u64>,
}

#[cfg(target_vendor = "apple")]
fn origin(pid: u32) -> Option<Origin> {
    let info =
        libproc::proc_pid::pidinfo::<libproc::bsd_info::BSDInfo>(i32::try_from(pid).ok()?, 0)
            .ok()?;
    Some(Origin {
        parent: info.pbi_ppid,
        started: info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
        terminal: (info.e_tdev != 0 && info.e_tdev != u32::MAX).then_some(u64::from(info.e_tdev)),
    })
}

#[cfg(not(target_vendor = "apple"))]
fn origin(pid: u32) -> Option<Origin> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let fields: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
    let terminal: u64 = fields.get(4)?.parse().ok()?;
    Some(Origin {
        parent: fields.get(1)?.parse().ok()?,
        started: fields.get(19)?.parse().ok()?,
        terminal: (terminal != 0).then_some(terminal),
    })
}

pub(crate) fn agent_above(
    pid: u32,
    claudes: &HashMap<u32, String>,
    environ_of: impl Fn(u32) -> Environ,
    parent_of: impl Fn(u32) -> Option<u32>,
    terminal_agent: impl Fn(u32) -> Option<String>,
) -> Option<String> {
    #[cfg(feature = "test-support")]
    CLASSIFIED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let caller = environ_of(pid);
    if claudes.is_empty() && caller != Environ::Unreadable {
        return match caller {
            Environ::Marked(agent) => Some(agent),
            _ => None,
        };
    }
    let mut chain = Vec::new();
    let mut at = Some(pid);
    for _ in 0..MAX_DEPTH {
        let Some(current) = at else { break };
        if let Some(agent) = claudes.get(&current) {
            return Some(agent.clone());
        }
        chain.push(current);
        at = parent_of(current);
    }
    let mut unreadable = Vec::new();
    for at in chain {
        match environ_of(at) {
            Environ::Marked(agent) => return Some(agent),
            Environ::Unreadable => unreadable.push(at),
            Environ::NoMark => {}
        }
    }
    unreadable.into_iter().find_map(terminal_agent)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ptys(pid: u32) -> Option<u64> {
        Some(u64::from(pid) / 10)
    }

    #[test]
    fn dc12716_a_reused_terminal_number_is_not_the_ended_agents() {
        let mut owners = HashMap::from([(7, "n".to_owned())]);
        let known = ["n".to_owned()];
        update_owners(&mut owners, &[], &[71], &known, ptys);
        assert_eq!(owners.get(&7), None);
    }

    #[test]
    fn dc12716_a_reused_terminal_number_is_the_new_agents() {
        let mut owners = HashMap::from([(7, "n".to_owned())]);
        let known = ["n".to_owned(), "m".to_owned()];
        update_owners(&mut owners, &[("m".to_owned(), 71)], &[71], &known, ptys);
        assert_eq!(owners.get(&7).map(String::as_str), Some("m"));
    }

    #[test]
    fn dc12716_a_removed_agent_leaves_no_terminal_record() {
        let mut owners = HashMap::from([(7, "n".to_owned())]);
        update_owners(&mut owners, &[], &[], &["m".to_owned()], ptys);
        assert!(owners.is_empty());
    }

    #[test]
    fn dc12716_an_ended_agent_still_in_the_project_keeps_its_terminal() {
        let mut owners = HashMap::from([(7, "n".to_owned())]);
        update_owners(&mut owners, &[], &[], &["n".to_owned()], ptys);
        assert_eq!(owners.get(&7).map(String::as_str), Some("n"));
    }

    fn marked(yes: bool, agent: &str) -> Environ {
        if yes {
            Environ::Marked(agent.to_owned())
        } else {
            Environ::NoMark
        }
    }

    fn terminal_table(pid: u32) -> Option<String> {
        match pid {
            30 => Some(700),
            20 => Some(700),
            40 => Some(900),
            _ => None,
        }
        .and_then(|tty| match tty {
            700 => Some("running".to_owned()),
            800 => Some("ended".to_owned()),
            _ => None,
        })
    }

    fn tree(pid: u32) -> Option<u32> {
        match pid {
            30 => Some(20),
            20 => Some(1),
            _ => None,
        }
    }

    #[test]
    fn dc12684a_an_unreadable_environment_is_not_no_mark() {
        let asked = |caller: Environ| {
            agent_above(
                30,
                &HashMap::new(),
                move |pid| {
                    if pid == 30 {
                        caller.clone()
                    } else {
                        Environ::NoMark
                    }
                },
                tree,
                terminal_table,
            )
        };
        assert_eq!(asked(Environ::Unreadable).as_deref(), Some("running"));
        assert_eq!(asked(Environ::NoMark), None);
    }

    #[test]
    fn dc12684a_a_marked_parent_above_an_unreadable_caller_still_decides() {
        let environ = |pid| match pid {
            30 => Environ::Unreadable,
            20 => Environ::Marked("n".to_owned()),
            _ => Environ::NoMark,
        };
        assert_eq!(
            agent_above(30, &HashMap::new(), environ, tree, terminal_table).as_deref(),
            Some("n")
        );
    }

    #[test]
    fn dc12684b_an_unreadable_caller_on_an_agents_terminal_is_that_agent() {
        let ended = |pid| (pid == 30).then(|| "ended".to_owned());
        let environ = |_| Environ::Unreadable;
        assert_eq!(
            agent_above(30, &HashMap::new(), environ, tree, ended).as_deref(),
            Some("ended")
        );
        assert_eq!(
            agent_above(30, &HashMap::new(), environ, tree, terminal_table).as_deref(),
            Some("running")
        );
    }

    #[test]
    fn dc12684b_an_unreadable_caller_on_another_terminal_is_the_user() {
        let environ = |_| Environ::Unreadable;
        assert_eq!(
            agent_above(40, &HashMap::new(), environ, |_| None, terminal_table),
            None
        );
        assert_eq!(
            agent_above(50, &HashMap::new(), environ, |_| None, terminal_table),
            None
        );
    }

    #[test]
    fn dc12684b_a_terminal_is_read_once_per_pid_and_start() {
        let table = std::sync::Mutex::new(None);
        let reads = std::cell::Cell::new(0);
        let read = || {
            reads.set(reads.get() + 1);
            Some(7_u64)
        };
        assert_eq!(once(&table, (1_u32, 2_u64), read), Some(7));
        assert_eq!(once(&table, (1_u32, 2_u64), read), Some(7));
        assert_eq!(reads.get(), 1);
        once(&table, (1_u32, 3_u64), read);
        assert_eq!(reads.get(), 2);
    }

    #[test]
    fn h21_a_caller_is_the_agent_whose_claude_it_descends_from() {
        let claudes = HashMap::from([(10, "a1".to_owned())]);
        let tree = |pid| match pid {
            30 => Some(20),
            20 => Some(10),
            10 => Some(1),
            _ => None,
        };
        let above = |pid, claudes| agent_above(pid, claudes, |_| Environ::NoMark, tree, |_| None);
        assert_eq!(above(30, &claudes).as_deref(), Some("a1"));
        assert_eq!(above(10, &claudes).as_deref(), Some("a1"));
        assert_eq!(above(40, &claudes), None);
        assert_eq!(above(20, &HashMap::new()), None);
    }

    #[test]
    fn dc12501a_marks_find_the_agent_when_the_parents_do_not() {
        let tree = |pid| (pid == 30).then_some(20);
        let marks = |pid| marked(pid == 30, "a1");
        assert_eq!(
            agent_above(30, &HashMap::new(), marks, tree, |_| None).as_deref(),
            Some("a1")
        );
        assert_eq!(
            agent_above(30, &HashMap::new(), |_| Environ::NoMark, tree, |_| None),
            None
        );
    }

    #[test]
    fn dc12548a_a_parents_marks_find_the_agent_when_the_callers_do_not() {
        let claudes = HashMap::from([(10, "m".to_owned())]);
        let tree = |pid| match pid {
            30 => Some(20),
            20 => Some(1),
            _ => None,
        };
        let marks = |pid| marked(pid == 20, "n");
        assert_eq!(
            agent_above(30, &claudes, marks, tree, |_| None).as_deref(),
            Some("n")
        );
        assert_eq!(
            agent_above(30, &claudes, |_| Environ::NoMark, tree, |_| None),
            None
        );
    }

    #[test]
    fn h21_a_parent_loop_is_no_agent() {
        let claudes = HashMap::from([(10, "a1".to_owned())]);
        assert_eq!(
            agent_above(5, &claudes, |_| Environ::NoMark, |_| Some(6), |_| None),
            None
        );
    }

    #[test]
    fn r3696a_parent_walk_spawns_no_process() {
        const CHILD: &str = "R3696A_SHIM";
        if let Some(ran) = std::env::var_os(CHILD) {
            assert_eq!(
                parent_of(std::process::id()),
                Some(std::os::unix::process::parent_id())
            );
            assert!(
                !std::path::Path::new(&ran).exists(),
                "the parent lookup ran `ps`"
            );
            return;
        }
        let dir = tempfile::tempdir().unwrap();
        let ran = dir.path().join("ran");
        let shim = dir.path().join("ps");
        std::fs::write(&shim, format!("#!/bin/sh\ntouch '{}'\n", ran.display())).unwrap();
        std::fs::set_permissions(&shim, std::os::unix::fs::PermissionsExt::from_mode(0o755))
            .unwrap();
        let path = std::env::var_os("PATH").unwrap_or_default();
        let shimmed = std::env::join_paths(
            std::iter::once(dir.path().to_path_buf()).chain(std::env::split_paths(&path)),
        )
        .unwrap();
        let status = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "peer::tests::r3696a_parent_walk_spawns_no_process",
            ])
            .env("PATH", shimmed)
            .env(CHILD, &ran)
            .status()
            .unwrap();
        assert!(status.success());
    }
}
