use std::io;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

const END_BOUND: Duration = Duration::from_secs(5);

pub fn isolate(
    command: &mut Command,
    project: &Path,
    home: &Path,
    inherited: impl IntoIterator<Item = std::ffi::OsString>,
) {
    for name in inherited {
        let text = name.to_string_lossy();
        if ["HC_", "ROUNDUP_", "RUPD_"]
            .iter()
            .any(|prefix| text.starts_with(prefix))
        {
            command.env_remove(&name);
        }
    }
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    project.hash(&mut hasher);
    command.env("HOME", home);
    command.env(
        "RUPD_CORE_SESSION",
        format!("t{:08x}", hasher.finish() as u32),
    );
}

pub struct ScratchHome {
    home: PathBuf,
    resolved: PathBuf,
}

impl ScratchHome {
    pub fn new(home: &Path) -> io::Result<Self> {
        Self::outside(&real_homes(std::env::home_dir())?, home)
    }

    pub fn outside(real: &[PathBuf], home: &Path) -> io::Result<Self> {
        let resolved = match (home.canonicalize(), home.parent(), home.file_name()) {
            (Ok(found), ..) => found,
            (Err(_), Some(parent), Some(name)) => parent.canonicalize()?.join(name),
            (Err(err), ..) => return Err(err),
        };
        let temporary = [std::env::temp_dir(), PathBuf::from("/tmp")]
            .iter()
            .filter_map(|dir| dir.canonicalize().ok())
            .any(|dir| resolved != dir && resolved.starts_with(dir));
        let is_real = real
            .iter()
            .any(|dir| dir.canonicalize().is_ok_and(|dir| dir == resolved));
        if !temporary || is_real {
            return Err(io::Error::other(format!(
                "{} is no scratch HOME: a test ends processes only under a temporary folder",
                home.display()
            )));
        }
        Ok(Self {
            home: home.to_owned(),
            resolved,
        })
    }

    pub fn path(&self) -> &Path {
        &self.home
    }
}

pub fn end_cores(
    home: &ScratchHome,
    core: Option<&Path>,
    path: &std::ffi::OsStr,
) -> io::Result<()> {
    if let Some(core) = core {
        stop_sessions(home.path(), core, path);
    }
    let started = Instant::now();
    loop {
        let held = running_under(home)?;
        if held.is_empty() {
            return Ok(());
        }
        if started.elapsed() > END_BOUND {
            return Err(io::Error::other(format!(
                "still running under {}: {held:?}",
                home.path().display()
            )));
        }
        Command::new("kill")
            .arg("-9")
            .args(&held)
            .stderr(Stdio::null())
            .status()?;
        std::thread::park_timeout(Duration::from_millis(50));
    }
}

fn running_under(home: &ScratchHome) -> io::Result<Vec<String>> {
    let table = printed(Command::new("ps").args(["axeww", "-o", "pid=,ppid=,command="]))?;
    let servers = if cfg!(target_os = "macos") {
        servers_under(&open_core_files()?, &home.resolved)
    } else {
        Vec::new()
    };
    Ok(held_by(&table, &servers, home.path(), std::process::id()))
}

fn open_core_files() -> io::Result<String> {
    let out = Command::new("lsof")
        .args(["-w", "-nP", "-c", "herdr-core", "-a", "-d", "0-9", "-Fpn"])
        .output()?;
    if out.status.success() || out.stderr.is_empty() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(io::Error::other(format!(
        "lsof failed: {}",
        String::from_utf8_lossy(&out.stderr)
    )))
}

pub fn servers_under(open_files: &str, home: &Path) -> Vec<String> {
    let state = home.join(".local/state/herdr-core");
    let mut servers = Vec::new();
    let mut pid = "";
    for line in open_files.lines() {
        if let Some(next) = line.strip_prefix('p') {
            pid = next;
        } else if let Some(file) = line.strip_prefix('n')
            && Path::new(file).starts_with(&state)
            && !servers.iter().any(|known| known == pid)
        {
            servers.push(pid.to_owned());
        }
    }
    servers
}

pub fn held_by(table: &str, servers: &[String], home: &Path, own: u32) -> Vec<String> {
    let rows: Vec<(&str, &str, &str)> = table
        .lines()
        .filter_map(|line| {
            let (pid, rest) = line.trim().split_once(' ')?;
            let (parent, command) = rest.trim_start().split_once(' ')?;
            Some((pid, parent, command))
        })
        .collect();
    let own = own.to_string();
    let mut spared = vec![own.as_str()];
    while let Some((_, parent, _)) = rows
        .iter()
        .find(|(pid, parent, _)| spared.last() == Some(pid) && !spared.contains(parent))
    {
        spared.push(parent);
    }
    let wanted = format!("HOME={}", home.display());
    rows.iter()
        .filter(|(pid, ..)| !spared.contains(pid))
        .filter(|(pid, _, command)| {
            servers.iter().any(|server| server == pid)
                || command.split_whitespace().any(|word| word == wanted)
        })
        .map(|(pid, ..)| (*pid).to_owned())
        .collect()
}

fn printed(command: &mut Command) -> io::Result<String> {
    let out = command.output()?;
    if !out.stdout.is_empty() {
        return Ok(String::from_utf8_lossy(&out.stdout).into_owned());
    }
    Err(io::Error::other(format!(
        "{command:?} printed nothing ({}): {}",
        out.status,
        String::from_utf8_lossy(&out.stderr)
    )))
}

pub fn real_homes(home: Option<PathBuf>) -> io::Result<Vec<PathBuf>> {
    let account = printed(Command::new("sh").args(["-c", "eval echo \"~$(id -un)\""]))?;
    Ok(home
        .into_iter()
        .chain([PathBuf::from(account.trim_end())])
        .collect())
}

fn stop_sessions(home: &Path, core: &Path, path: &std::ffi::OsStr) {
    let Ok(sessions) = std::fs::read_dir(home.join(".local/state/herdr-core")) else {
        return;
    };
    let scratch = |name: &std::ffi::OsStr| !name.to_string_lossy().starts_with("roundup");
    for session in sessions
        .flatten()
        .filter(|entry| entry.path().is_dir() && scratch(&entry.file_name()))
    {
        let _ = Command::new(core)
            .env_clear()
            .env("HOME", home)
            .env("HC_SESSION", session.file_name())
            .env("PATH", path)
            .args(["server", "stop"])
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status();
    }
}
