use std::path::Path;
use std::process::{Command, Stdio};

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

pub fn end_cores(home: &Path, core: &Path, path: &std::ffi::OsStr, survivors: bool) {
    stop_sessions(home, core, path);
    if !survivors {
        kill_under(home);
    }
}

fn kill_under(home: &Path) {
    let Ok(table) = Command::new("ps")
        .args(["axeww", "-o", "pid=,command="])
        .stderr(Stdio::null())
        .output()
    else {
        return;
    };
    let wanted = format!("HOME={}", home.display());
    for line in String::from_utf8_lossy(&table.stdout).lines() {
        let (pid, rest) = line.trim().split_once(' ').unwrap_or_default();
        let held = rest.match_indices(&wanted).any(|(at, _)| {
            rest[..at].ends_with(' ')
                && rest[at + wanted.len()..]
                    .chars()
                    .next()
                    .is_none_or(char::is_whitespace)
        });
        if held
            && pid
                .parse::<u32>()
                .is_ok_and(|pid| pid != std::process::id())
        {
            let _ = Command::new("kill")
                .args(["-9", pid])
                .stderr(Stdio::null())
                .status();
        }
    }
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
