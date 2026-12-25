use std::path::{Path, PathBuf};

pub(crate) fn home(var: impl Fn(&str) -> Option<std::ffi::OsString>) -> Option<PathBuf> {
    var("ROUNDUP_HOME")
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| Path::new(&home).join(".roundup")))
}
