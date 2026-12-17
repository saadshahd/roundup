const TMPDIR_LIMIT: usize = 60;

pub(crate) fn core_tmpdir(tmpdir: Option<String>) -> Option<(String, String)> {
    let tmpdir = tmpdir?;
    if tmpdir.len() <= TMPDIR_LIMIT {
        return Some(("TMPDIR".to_owned(), tmpdir));
    }
    let short = short_private_dir(&tmpdir).map_or(tmpdir, |dir| dir.to_string_lossy().into_owned());
    Some(("TMPDIR".to_owned(), short))
}

fn short_private_dir(tmpdir: &str) -> Option<std::path::PathBuf> {
    use sha2::{Digest, Sha256};
    use std::os::unix::fs::{DirBuilderExt, MetadataExt};
    let owner = std::fs::metadata(tmpdir).ok()?.uid();
    let digest = Sha256::digest(format!("{owner}:{tmpdir}"));
    let name: String = digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let dir = std::path::Path::new("/tmp").join(format!("rc-{name}"));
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
