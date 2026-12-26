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

impl Agents {
    pub fn agent_of_peer(&self, pid: u32) -> Option<String> {
        let claudes: HashMap<u32, String> = self
            .running_programs()
            .into_iter()
            .map(|(id, pid)| (pid, id))
            .collect();
        let launched_for = |pid| marks_of(self.dir.as_path(), pid);
        agent_above(pid, &claudes, launched_for, parent_of)
    }
}

type MarkKey = (std::path::PathBuf, u32, u64);

static MARKS: std::sync::Mutex<Option<HashMap<MarkKey, Option<String>>>> =
    std::sync::Mutex::new(None);

fn marks_of(dir: &std::path::Path, pid: u32) -> Option<String> {
    let id = sysinfo::Pid::from_u32(pid);
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&[id]),
        false,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    let key = (dir.to_owned(), pid, system.process(id)?.start_time());
    let mut seen = MARKS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    let seen = seen.get_or_insert_with(HashMap::new);
    if seen.len() > 4096 {
        seen.clear();
    }
    seen.entry(key)
        .or_insert_with(|| {
            let environ = crate::guard::inherited_environ(pid);
            crate::guard::marks::launched_for(&environ, dir.as_os_str()).map(str::to_owned)
        })
        .clone()
}

pub(crate) fn parent_of(pid: u32) -> Option<u32> {
    #[cfg(feature = "test-support")]
    LOOKUPS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let parent = native_parent(pid)?;
    (parent > 0 && parent != pid).then_some(parent)
}

#[cfg(target_vendor = "apple")]
fn native_parent(pid: u32) -> Option<u32> {
    let info =
        libproc::proc_pid::pidinfo::<libproc::bsd_info::BSDInfo>(i32::try_from(pid).ok()?, 0)
            .ok()?;
    Some(info.pbi_ppid)
}

#[cfg(not(target_vendor = "apple"))]
fn native_parent(pid: u32) -> Option<u32> {
    std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .ok()?
        .rsplit_once(')')?
        .1
        .split_whitespace()
        .nth(1)?
        .parse()
        .ok()
}

pub(crate) fn agent_above(
    pid: u32,
    claudes: &HashMap<u32, String>,
    launched_for: impl Fn(u32) -> Option<String>,
    parent_of: impl Fn(u32) -> Option<u32>,
) -> Option<String> {
    #[cfg(feature = "test-support")]
    CLASSIFIED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let marked = launched_for(pid);
    if claudes.is_empty() {
        return marked;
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
    marked.or_else(|| chain.into_iter().skip(1).find_map(launched_for))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn h21_a_caller_is_the_agent_whose_claude_it_descends_from() {
        let claudes = HashMap::from([(10, "a1".to_owned())]);
        let tree = |pid| match pid {
            30 => Some(20),
            20 => Some(10),
            10 => Some(1),
            _ => None,
        };
        let above = |pid, claudes| agent_above(pid, claudes, |_| None, tree);
        assert_eq!(above(30, &claudes).as_deref(), Some("a1"));
        assert_eq!(above(10, &claudes).as_deref(), Some("a1"));
        assert_eq!(above(40, &claudes), None);
        assert_eq!(above(20, &HashMap::new()), None);
    }

    #[test]
    fn dc12501a_marks_find_the_agent_when_the_parents_do_not() {
        let tree = |pid| (pid == 30).then_some(20);
        let marks = |pid| (pid == 30).then(|| "a1".to_owned());
        assert_eq!(
            agent_above(30, &HashMap::new(), marks, tree).as_deref(),
            Some("a1")
        );
        assert_eq!(agent_above(30, &HashMap::new(), |_| None, tree), None);
    }

    #[test]
    fn dc12548a_a_parents_marks_find_the_agent_when_the_callers_do_not() {
        let claudes = HashMap::from([(10, "m".to_owned())]);
        let tree = |pid| match pid {
            30 => Some(20),
            20 => Some(1),
            _ => None,
        };
        let marks = |pid| (pid == 20).then(|| "n".to_owned());
        assert_eq!(agent_above(30, &claudes, marks, tree).as_deref(), Some("n"));
        assert_eq!(agent_above(30, &claudes, |_| None, tree), None);
    }

    #[test]
    fn h21_a_parent_loop_is_no_agent() {
        let claudes = HashMap::from([(10, "a1".to_owned())]);
        assert_eq!(agent_above(5, &claudes, |_| None, |_| Some(6)), None);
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
