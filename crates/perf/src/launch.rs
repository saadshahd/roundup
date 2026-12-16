//! Wait for run-owned executables before removing their data, including an App's Daemon.
use std::io;
use std::path::Path;
use std::time::{Duration, Instant};
use sysinfo::{
    Pid, ProcessRefreshKind, ProcessStatus, ProcessesToUpdate, Signal, System, UpdateKind,
};
use tokio::process::{Child, Command};

#[path = "../../rupd/tests/support/isolate.rs"]
mod isolate;

pub(crate) struct Scratch {
    home: tempfile::TempDir,
    session: std::ffi::OsString,
}

impl Scratch {
    pub(crate) fn home(&self) -> &Path {
        self.home.path()
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::process::Command::new("herdr-core")
            .env_clear()
            .env("HOME", self.home.path())
            .env("HC_SESSION", &self.session)
            .env("PATH", std::env::var_os("PATH").unwrap_or_default())
            .args(["server", "stop"])
            .stdout(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .status();
    }
}

pub(crate) fn daemon(rupd: &Path, project: &Path) -> io::Result<(Command, Scratch)> {
    let home = tempfile::Builder::new()
        .prefix("perf-home")
        .tempdir_in("/tmp")?;
    let mut command = Command::new(rupd);
    isolate::isolate(
        command.as_std_mut(),
        project,
        home.path(),
        std::env::vars_os().map(|(name, _)| name),
    );
    let session = command
        .as_std()
        .get_envs()
        .find_map(|(name, value)| (name == "RUPD_CORE_SESSION").then_some(value).flatten())
        .map(ToOwned::to_owned)
        .ok_or_else(|| io::Error::other("isolate names no core session"))?;
    command.arg(project);
    Ok((command, Scratch { home, session }))
}

pub(crate) async fn finish<T>(
    dir: tempfile::TempDir,
    child: &mut Child,
    app: bool,
    result: io::Result<T>,
) -> io::Result<T> {
    if let Err(err) = stop(child, app, dir.path()).await {
        let path = dir.keep();
        return Err(io::Error::other(format!(
            "{err}; retained data at {}",
            path.display()
        )));
    }
    let path = dir.keep();
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Skip);
    for attempt in 0..20 {
        match std::fs::remove_dir_all(&path) {
            Ok(()) => break,
            Err(err) if err.kind() == io::ErrorKind::NotFound => break,
            Err(_) if attempt < 19 => {
                tick.tick().await;
            }
            Err(err) => return Err(err),
        }
    }
    result
}

async fn stop(child: &mut Child, app: bool, dir: &std::path::Path) -> io::Result<()> {
    let mut system = System::new();
    let mut descendants = Vec::new();
    if app {
        let id = child.id();
        if let Some(id) = id {
            let root = Pid::from_u32(id);
            system.refresh_processes(ProcessesToUpdate::Some(&[root]), true);
            if let Some(owner) = system.process(root)
                && !matches!(owner.status(), ProcessStatus::Zombie | ProcessStatus::Dead)
                && !owner.kill_with(Signal::Stop).unwrap_or(false)
            {
                return Err(io::Error::other(
                    "cannot pause the App before stopping its Daemon",
                ));
            }
            let deadline = Instant::now() + Duration::from_secs(10);
            loop {
                // sysinfo on macOS reads the BSD process status only on insertion.
                system = System::new();
                system.refresh_processes(ProcessesToUpdate::Some(&[root]), true);
                if system.process(root).is_none_or(|p| {
                    matches!(
                        p.status(),
                        ProcessStatus::Stop | ProcessStatus::Zombie | ProcessStatus::Dead
                    )
                }) {
                    break;
                }
                if Instant::now() >= deadline {
                    return Err(io::Error::other("the App did not pause"));
                }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
            // A stopped App cannot launch another Daemon between enumeration and termination.
            system.refresh_processes(ProcessesToUpdate::All, true);
            let mut owners = vec![root];
            let mut cursor = 0;
            while let Some(&owner) = owners.get(cursor) {
                for (pid, process) in system.processes() {
                    if process.parent() == Some(owner) && !owners.contains(pid) {
                        descendants.push((*pid, process.start_time()));
                        owners.push(*pid);
                    }
                }
                cursor += 1;
            }
        }
        let home = std::path::absolute(dir.join("home"))?;
        if home.exists() {
            for session in [None, Some("roundup")] {
                let mut cmd = std::process::Command::new("herdr-core");
                cmd.env_clear()
                    .env("HOME", &home)
                    .env("PATH", std::env::var_os("PATH").unwrap_or_default())
                    .args(["server", "stop"])
                    .stdout(std::process::Stdio::null())
                    .stderr(std::process::Stdio::null());
                if let Some(session) = session {
                    cmd.env("HC_SESSION", session);
                }
                let _ = cmd.status();
            }
        }
        // Even if the App already exited, its orphaned Daemon still carries this run's data override.
        system.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing()
                .with_environ(UpdateKind::Always)
                .with_cmd(UpdateKind::Always),
        );
        let mut owned = std::ffi::OsString::from("ROUNDUP_DATA_DIR=");
        owned.push(std::path::absolute(dir.join("data"))?);
        let mut owned_home = std::ffi::OsString::from("HOME=");
        owned_home.push(&home);
        let home_str = home.to_string_lossy();
        for (pid, process) in system.processes() {
            let matches_run = process.environ().contains(&owned)
                || process.environ().contains(&owned_home)
                || process
                    .cmd()
                    .iter()
                    .any(|arg| arg.to_string_lossy().contains(home_str.as_ref()));
            if matches_run
                && !descendants.iter().any(|(known, _)| known == pid)
                && Some(pid.as_u32()) != id
                && pid.as_u32() != std::process::id()
            {
                descendants.push((*pid, process.start_time()));
            }
        }
        for (pid, started) in descendants.iter().rev() {
            if let Some(process) = system.process(*pid)
                && process.start_time() == *started
            {
                process.kill();
            }
        }
    }
    child.kill().await?;
    child.wait().await?;
    let deadline = Instant::now() + Duration::from_secs(10);
    loop {
        system = System::new();
        system.refresh_processes(ProcessesToUpdate::All, true);
        let alive = descendants.iter().any(|(pid, started)| {
            system.process(*pid).is_some_and(|process| {
                process.start_time() == *started
                    && !matches!(
                        process.status(),
                        ProcessStatus::Zombie | ProcessStatus::Dead
                    )
            })
        });
        if !alive {
            return Ok(());
        }
        if Instant::now() >= deadline {
            return Err(io::Error::other("the App's Daemon did not exit"));
        }
        tokio::time::sleep(Duration::from_millis(10)).await;
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::ffi::OsStr;

    #[test]
    fn mc59a_a_measured_daemon_gets_no_live_core_and_its_own_session() {
        let (command, home) = daemon(Path::new("rupd"), Path::new("/p")).unwrap();
        let set: std::collections::HashMap<_, _> = command.as_std().get_envs().collect();
        let session = set[OsStr::new("RUPD_CORE_SESSION")]
            .unwrap()
            .to_string_lossy();
        assert!(!session.starts_with("roundup"), "{session}");
        assert_eq!(set[OsStr::new("HOME")], Some(home.home.path().as_os_str()));
        for (name, _) in std::env::vars_os() {
            let text = name.to_string_lossy();
            let live = ["HC_", "ROUNDUP_", "RUPD_"]
                .iter()
                .any(|p| text.starts_with(p));
            if live && text != "RUPD_CORE_SESSION" {
                assert_eq!(
                    set.get(name.as_os_str()),
                    Some(&None),
                    "{text} reaches the Daemon"
                );
            }
        }
    }
}
