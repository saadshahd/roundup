use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::Path;

use fd_lock::RwLock;
use serde::Serialize;
use serde::de::DeserializeOwned;

pub(super) fn read<T: DeserializeOwned + Default>(path: &Path) -> T {
    std::fs::read(path)
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default()
}

pub(super) fn update<T: DeserializeOwned + Default + Serialize>(
    path: &Path,
    change: impl FnOnce(&mut T) -> bool,
) -> std::io::Result<()> {
    let mut lock = RwLock::new(lock_file(path)?);
    let _locked = lock.write()?;
    let mut value: T = read(path);
    if !change(&mut value) {
        return Ok(());
    }
    let dir = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(dir)?;
    temp.write_all(&serde_json::to_vec(&value)?)?;
    temp.persist(path).map_err(|err| err.error)?;
    Ok(())
}

fn lock_file(path: &Path) -> std::io::Result<File> {
    let mut name = path.as_os_str().to_owned();
    name.push(".lock");
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(name)
}
