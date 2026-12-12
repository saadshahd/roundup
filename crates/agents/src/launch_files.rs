//! Atomic launch-file writes shared by every Adapter.

use rpc::RpcError;
use serde_json::Value;
use std::ffi::OsString;
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};

/// Write to a fresh file beside `path`, then rename it over `path` itself, so a reader never sees
/// half a file and two writers never share a temp file. A symlink at `path` is replaced, never
/// written through: the files in the Project are not ours to trust. The old permissions are kept
/// (the config holds credentials).
pub(crate) fn replace_file(path: &Path, value: &Value) -> std::io::Result<()> {
    replace_bytes(path, &serde_json::to_vec_pretty(value)?)
}

/// [`replace_file`] for text.
pub(crate) fn replace_text(path: &Path, text: &str) -> std::io::Result<()> {
    replace_bytes(path, text.as_bytes())
}

fn replace_bytes(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let parent = path.parent().unwrap_or(Path::new("."));
    std::fs::create_dir_all(parent)?;
    let mut staged = tempfile::NamedTempFile::new_in(parent)?;
    staged.write_all(bytes)?;
    staged.as_file().sync_all()?;
    if let Ok(existing) = std::fs::symlink_metadata(path)
        && existing.is_file()
    {
        staged.as_file().set_permissions(existing.permissions())?;
    }
    staged.persist(path).map_err(|err| err.error)?;
    Ok(())
}

pub(crate) fn is_symlink(path: &Path) -> bool {
    std::fs::symlink_metadata(path).is_ok_and(|meta| meta.file_type().is_symlink())
}

/// Delete an Agent's launch folder: a symlink there is removed, never followed, and a folder that is
/// already gone is no error.
pub(crate) fn discard_dir(dir: &Path) -> std::io::Result<()> {
    if is_symlink(dir) {
        return std::fs::remove_file(dir);
    }
    match std::fs::remove_dir_all(dir) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// The executable `bin` names, on `path` when it has no folder part; a miss names `product` and
/// the `variable` that overrides it.
pub(crate) fn resolve(
    bin: &OsString,
    path: Option<&OsString>,
    product: &str,
    variable: &str,
) -> Result<PathBuf, RpcError> {
    let named = Path::new(bin);
    let runnable = |file: &Path| {
        std::fs::metadata(file)
            .is_ok_and(|meta| meta.is_file() && meta.permissions().mode() & 0o111 != 0)
    };
    let found = if named.components().count() > 1 || named.is_absolute() {
        runnable(named).then(|| named.to_owned())
    } else {
        path.and_then(|paths| {
            std::env::split_paths(paths)
                .map(|dir| dir.join(named))
                .find(|file| runnable(file))
        })
    };
    found.ok_or_else(|| {
        RpcError::internal(format!(
            "{product} executable {} not found; install it or set {variable}",
            named.display()
        ))
    })
}

/// A43: `rup`'s folder first, then the `PATH` the Daemon has.
pub(crate) fn path_with(rup_dir: &Path, current: Option<OsString>) -> String {
    let mut path = rup_dir.as_os_str().to_owned();
    if let Some(next) = current.filter(|next| !next.is_empty()) {
        path.push(":");
        path.push(next);
    }
    path.to_string_lossy().into_owned()
}
