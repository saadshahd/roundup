use std::io;
use std::path::{Path, PathBuf};
use std::time::Duration;

use rustix::process::{Pid, Signal, kill_process, test_kill_process};

const GRACE: Duration = Duration::from_secs(2);

pub struct Registry {
    dir: PathBuf,
}

impl Registry {
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn shared() -> io::Result<Self> {
        let mut dir = crate::socket_path()?.into_os_string();
        dir.push(".helpers");
        Ok(Self::new(dir))
    }

    pub fn start(
        &self,
        key: &str,
        user: u32,
        spawn: impl FnOnce() -> io::Result<u32>,
    ) -> io::Result<u32> {
        if let Some((helper, mut users)) = self.read(key).filter(|(helper, _)| alive(*helper)) {
            if !users.contains(&user) {
                users.push(user);
                self.write(key, helper, &users)?;
            }
            return Ok(helper);
        }
        let helper = spawn()?;
        self.write(key, helper, &[user])?;
        Ok(helper)
    }

    pub fn end_orphan(&self, key: &str) {
        let Some((helper, users)) = self.read(key) else {
            return;
        };
        if users.iter().any(|user| alive(*user)) {
            return;
        }
        if alive(helper) {
            signal(helper, Signal::TERM);
            std::thread::sleep(GRACE);
            if alive(helper) {
                signal(helper, Signal::KILL);
            }
        }
        drop(std::fs::remove_file(self.dir.join(key)));
    }

    pub fn sweep(&self, log: impl FnOnce(&str)) -> usize {
        let Ok(entries) = std::fs::read_dir(&self.dir) else {
            return 0;
        };
        let mut ended = Vec::new();
        for path in entries.flatten().map(|entry| entry.path()) {
            let Some((helper, users)) = read_file(&path) else {
                continue;
            };
            if users.iter().any(|user| alive(*user)) {
                continue;
            }
            if alive(helper) {
                ended.push(helper);
                signal(helper, Signal::TERM);
            }
            drop(std::fs::remove_file(&path));
        }
        if !ended.is_empty() {
            std::thread::sleep(GRACE);
        }
        for pid in ended.iter().filter(|pid| alive(**pid)) {
            signal(*pid, Signal::KILL);
        }
        if !ended.is_empty() {
            log(&format!(
                "info: ended {} helper(s) with no user",
                ended.len()
            ));
        }
        ended.len()
    }

    fn read(&self, key: &str) -> Option<(u32, Vec<u32>)> {
        read_file(&self.dir.join(key))
    }

    fn write(&self, key: &str, helper: u32, users: &[u32]) -> io::Result<()> {
        std::fs::create_dir_all(&self.dir)?;
        let mut text = helper.to_string();
        for user in users {
            text.push_str(&format!("\n{user}"));
        }
        std::fs::write(self.dir.join(key), text)
    }
}

fn read_file(path: &Path) -> Option<(u32, Vec<u32>)> {
    let text = std::fs::read_to_string(path).ok()?;
    let mut pids = text.lines().filter_map(|line| line.parse().ok());
    Some((pids.next()?, pids.collect()))
}

fn signal(pid: u32, signal: Signal) {
    if let Some(pid) = i32::try_from(pid).ok().and_then(Pid::from_raw) {
        kill_process(pid, signal).ok();
    }
}

fn alive(pid: u32) -> bool {
    let Some(raw) = i32::try_from(pid).ok().and_then(Pid::from_raw) else {
        return false;
    };
    if test_kill_process(raw).is_err() {
        return false;
    }
    !std::fs::read_to_string(format!("/proc/{pid}/stat"))
        .map(|stat| {
            stat.rsplit(')')
                .next()
                .is_some_and(|rest| rest.trim_start().starts_with('Z'))
        })
        .unwrap_or_else(|_| zombie_by_table(pid))
}

fn zombie_by_table(pid: u32) -> bool {
    let pid = sysinfo::Pid::from_u32(pid);
    let mut system = sysinfo::System::new();
    system.refresh_processes_specifics(
        sysinfo::ProcessesToUpdate::Some(&[pid]),
        true,
        sysinfo::ProcessRefreshKind::nothing(),
    );
    system
        .process(pid)
        .is_some_and(|process| process.status() == sysinfo::ProcessStatus::Zombie)
}
