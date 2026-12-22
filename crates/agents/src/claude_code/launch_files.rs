use rpc::RpcError;
use serde_json::Value;
use std::io::ErrorKind;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

pub(super) use crate::launch_files::{is_symlink, replace_file, replace_text};

pub(super) fn read_kept(path: &Path) -> Result<Option<Vec<u8>>, RpcError> {
    match std::fs::read(path) {
        Ok(bytes) => Ok(Some(bytes)),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(None),
        Err(err) => Err(RpcError::internal(format!("{}: {err}", path.display()))),
    }
}

/// Claude Code's `proper-lockfile` default; a live holder refreshes every 5 s.
const STALE: Duration = Duration::from_secs(10);

/// The `<config>.lock` directory Claude Code holds while it saves its config.
pub(super) struct ConfigLock {
    path: PathBuf,
}

impl ConfigLock {
    pub(super) fn take(config: &Path) -> std::io::Result<Self> {
        let mut path = config.as_os_str().to_owned();
        path.push(".lock");
        let path = PathBuf::from(path);
        let located = |err: std::io::Error| {
            std::io::Error::new(err.kind(), format!("{}: {err}", path.display()))
        };
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(located)?;
        }
        let deadline = Instant::now() + STALE + Duration::from_secs(1);
        let mut pause = Duration::from_millis(5);
        loop {
            match std::fs::create_dir(&path) {
                Ok(()) => return Ok(Self { path }),
                Err(err) if err.kind() != ErrorKind::AlreadyExists => return Err(located(err)),
                Err(_) if is_stale(&path) => match std::fs::remove_dir(&path) {
                    Err(err) if err.kind() != ErrorKind::NotFound => return Err(located(err)),
                    _ => continue,
                },
                Err(_) if Instant::now() >= deadline => {
                    return Err(std::io::Error::other(format!(
                        "{} is still parked after {} s",
                        path.display(),
                        STALE.as_secs() + 1
                    )));
                }
                Err(_) => {}
            }
            std::thread::sleep(pause);
            pause = (pause * 2).min(Duration::from_millis(200));
        }
    }
}

impl Drop for ConfigLock {
    fn drop(&mut self) {
        if let Err(err) = std::fs::remove_dir(&self.path) {
            log::warn!(
                "agents: could not release the config lock: {err}; it goes stale in {} s",
                STALE.as_secs()
            );
        }
    }
}

/// `proper-lockfile` sets future mtimes, which are not stale.
fn is_stale(lock: &Path) -> bool {
    std::fs::metadata(lock)
        .and_then(|meta| meta.modified())
        .is_ok_and(|modified| modified.elapsed().is_ok_and(|age| age > STALE))
}

/// Follows symlinks (a dotfiles manager's), so a link stays a link.
pub(super) fn landing(path: &Path) -> std::io::Result<PathBuf> {
    match path.canonicalize() {
        Err(err) if err.kind() == ErrorKind::NotFound => match std::fs::read_link(path) {
            Ok(next) => landing(&path.parent().unwrap_or(Path::new("")).join(next)),
            Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::InvalidInput) => {
                Ok(path.to_owned())
            }
            Err(err) => Err(err),
        },
        found => found,
    }
}

/// Claude Code refuses a messaging socket in a folder others can reach.
pub(super) fn socket_folder() -> std::io::Result<tempfile::TempDir> {
    let folder = tempfile::Builder::new().prefix("rup-").tempdir()?;
    std::fs::set_permissions(folder.path(), std::fs::Permissions::from_mode(0o700))?;
    Ok(folder)
}

/// Claude Code's precedence: unlike JSON Merge Patch, null is a value and lists concatenate.
pub(super) fn merge_settings(base: &mut Value, next: Value) {
    match (base, next) {
        (Value::Object(base), Value::Object(next)) => {
            for (key, value) in next {
                merge_settings(base.entry(key).or_insert(Value::Null), value);
            }
        }
        (Value::Array(base), Value::Array(next)) => {
            for value in next {
                if !base.contains(&value) {
                    base.push(value);
                }
            }
        }
        (base, next) => *base = next,
    }
}

pub(super) fn user_settings(config: &Path, project: &Path) -> std::io::Result<Value> {
    user_settings_read(&|file| std::fs::read(file), config, project)
}

pub(super) type Read<'a> = &'a dyn Fn(&Path) -> std::io::Result<Vec<u8>>;

pub(super) fn user_settings_read(
    read: Read<'_>,
    config: &Path,
    project: &Path,
) -> std::io::Result<Value> {
    let mut settings = serde_json::json!({});
    for file in [
        config.join("settings.json"),
        project.join(".claude/settings.json"),
        project.join(".claude/settings.local.json"),
    ] {
        let bytes = match read(&file) {
            Ok(bytes) => bytes,
            Err(err) if err.kind() == ErrorKind::NotFound => continue,
            Err(err) => return Err(err),
        };
        let next: Value = serde_json::from_slice(&bytes)
            .map_err(|err| std::io::Error::other(format!("{}: {err}", file.display())))?;
        if !next.is_object() {
            return Err(std::io::Error::other(format!(
                "{}: settings must be an object",
                file.display()
            )));
        }
        merge_settings(&mut settings, next);
    }
    Ok(settings)
}
