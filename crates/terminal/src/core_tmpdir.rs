const TMPDIR_LIMIT: usize = 60;
#[cfg(feature = "test-support")]
const HOME_LIMIT: usize = 36;

pub(crate) fn core_tmpdir(tmpdir: Option<String>) -> Option<(String, String)> {
    let tmpdir = tmpdir?;
    if tmpdir.len() <= TMPDIR_LIMIT {
        return Some(("TMPDIR".to_owned(), tmpdir));
    }
    let short = short_private_dir(&tmpdir).map_or(tmpdir, |dir| dir.to_string_lossy().into_owned());
    Some(("TMPDIR".to_owned(), short))
}

fn short(prefix: &str, long: &str) -> std::path::PathBuf {
    use sha2::{Digest, Sha256};
    let name: String = Sha256::digest(long)
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    std::path::Path::new("/tmp").join(format!("{prefix}-{name}"))
}

#[cfg(feature = "test-support")]
pub(crate) fn short_home(home: std::path::PathBuf) -> std::path::PathBuf {
    if home.as_os_str().len() <= HOME_LIMIT {
        return home;
    }
    let link = short("rh", &home.to_string_lossy());
    let _ = std::os::unix::fs::symlink(&home, &link);
    link
}

fn short_private_dir(tmpdir: &str) -> Option<std::path::PathBuf> {
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let owner = std::fs::metadata(tmpdir).ok()?.uid();
    let dir = short("rc", &format!("{owner}:{tmpdir}"));
    match std::fs::DirBuilder::new().mode(0o700).create(&dir) {
        Ok(()) => {}
        Err(err) if err.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(_) => return None,
    }
    let meta = std::fs::symlink_metadata(&dir).ok()?;
    (meta.is_dir() && meta.uid() == owner && meta.mode() & 0o077 == 0).then_some(dir)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn lt10494a_long_tmpdir_is_replaced_by_a_short_private_one() {
        use std::os::unix::fs::MetadataExt;
        let long = tempfile::Builder::new()
            .prefix(&"l".repeat(70))
            .tempdir()
            .unwrap();
        let long = long.path().to_string_lossy().into_owned();
        assert!(long.len() > TMPDIR_LIMIT);
        let (_, short) = core_tmpdir(Some(long)).unwrap();
        assert!(short.len() + "/herdr-core.sock".len() <= 103);
        let meta = std::fs::metadata(&short).unwrap();
        assert!(meta.is_dir() && meta.mode() & 0o077 == 0);
    }

    #[test]
    fn lt10494a_short_tmpdir_is_forwarded() {
        assert_eq!(
            core_tmpdir(Some("/tmp/x".to_owned())),
            Some(("TMPDIR".to_owned(), "/tmp/x".to_owned()))
        );
    }
}
