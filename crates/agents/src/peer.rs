use std::collections::{HashMap, HashSet};
use std::sync::{Mutex, MutexGuard, PoisonError};

use crate::id::AgentId;
use crate::{Agent, Agents, Slot};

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

#[derive(Default)]
pub(crate) struct Launching(Mutex<HashSet<String>>);

impl Launching {
    fn ids(&self) -> MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    pub(crate) fn note(&self, id: &str, slot: &Slot) {
        if matches!(
            slot,
            Slot::Starting { .. } | Slot::Resuming { .. } | Slot::ResumeCleanup { .. }
        ) {
            self.ids().insert(id.to_owned());
        }
    }

    pub(crate) fn drop_published(&self, runs: &HashMap<AgentId, Agent>) {
        self.ids().retain(|id| {
            matches!(
                AgentId::parse(id).and_then(|id| runs.get(&id)),
                Some(Agent {
                    slot: Slot::Starting { .. }
                        | Slot::Resuming { .. }
                        | Slot::ResumeCleanup { .. }
                        | Slot::Closing,
                    ..
                })
            )
        });
    }
}

impl Agents {
    pub fn agent_of_peer(&self, pid: u32) -> Option<String> {
        let launching = self.shared.rail_view.launching.ids().clone();
        let claudes: HashMap<u32, String> = self
            .running_programs()
            .into_iter()
            .map(|(id, pid)| (pid, id))
            .collect();
        let launched_for = |pid| {
            let environ = crate::guard::inherited_environ(pid);
            crate::guard::marks::launched_for(&environ, self.dir.as_os_str()).map(str::to_owned)
        };
        agent_above(pid, &claudes, &launching, launched_for, parent_of)
    }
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
    launching: &HashSet<String>,
    launched_for: impl Fn(u32) -> Option<String>,
    parent_of: impl Fn(u32) -> Option<u32>,
) -> Option<String> {
    #[cfg(feature = "test-support")]
    CLASSIFIED.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    if claudes.is_empty() && launching.is_empty() {
        return None;
    }
    let mut at = Some(pid);
    for _ in 0..MAX_DEPTH {
        let current = at?;
        if let Some(agent) = claudes.get(&current) {
            return Some(agent.clone());
        }
        if !launching.is_empty()
            && let Some(agent) = launched_for(current).filter(|agent| launching.contains(agent))
        {
            return Some(agent);
        }
        at = parent_of(current);
    }
    None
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
        let above = |pid, claudes| agent_above(pid, claudes, &HashSet::new(), |_| None, tree);
        assert_eq!(above(30, &claudes).as_deref(), Some("a1"));
        assert_eq!(above(10, &claudes).as_deref(), Some("a1"));
        assert_eq!(above(40, &claudes), None);
        assert_eq!(above(20, &HashMap::new()), None);
    }

    #[test]
    fn h21_a_parent_loop_is_no_agent() {
        let claudes = HashMap::from([(10, "a1".to_owned())]);
        assert_eq!(
            agent_above(5, &claudes, &HashSet::new(), |_| None, |_| Some(6)),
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
