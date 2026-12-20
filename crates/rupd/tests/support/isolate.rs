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

pub fn end_cores(home: &Path, path: &std::ffi::OsStr) {
    let Ok(sessions) = std::fs::read_dir(home.join(".local/state/herdr-core")) else {
        return;
    };
    let Some(core) = std::env::split_paths(path)
        .map(|dir| dir.join("herdr-core"))
        .find(|candidate| candidate.is_file())
    else {
        return;
    };
    let scratch = |name: &std::ffi::OsStr| !name.to_string_lossy().starts_with("roundup");
    for session in sessions
        .flatten()
        .filter(|entry| entry.path().is_dir() && scratch(&entry.file_name()))
    {
        let _ = Command::new(&core)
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
