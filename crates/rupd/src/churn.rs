use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use walkdir::WalkDir;

pub(crate) type DirCounts = HashMap<String, u64>;

const DEPTH: usize = 4;
const BUDGET: Duration = Duration::from_millis(500);

pub(crate) fn churn(root: &Path, since: Option<SystemTime>) -> (DirCounts, Option<SystemTime>) {
    let started = Instant::now();
    let mut counts = DirCounts::new();
    let mut newest = since;
    let dirs = WalkDir::new(root)
        .min_depth(1)
        .max_depth(DEPTH)
        .into_iter()
        .filter_entry(|entry| entry.file_type().is_dir())
        .flatten();
    for entry in dirs {
        if started.elapsed() > BUDGET {
            break;
        }
        let Some(at) = entry.metadata().ok().and_then(|meta| meta.modified().ok()) else {
            continue;
        };
        newest = newest.max(Some(at));
        if since.is_some_and(|since| at > since)
            && let Some(dir) = top_dir(root, entry.path())
        {
            *counts.entry(dir).or_default() += 1;
        }
    }
    (counts, newest)
}

fn top_dir(root: &Path, path: &Path) -> Option<String> {
    let top = path.strip_prefix(root).ok()?.components().next()?;
    Some(format!("{}/", top.as_os_str().to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &Path, secs: u64) {
        std::fs::File::open(path)
            .unwrap()
            .set_modified(SystemTime::UNIX_EPOCH + Duration::from_secs(secs))
            .unwrap();
    }

    #[test]
    fn re10701_dirs_count_by_top_level_dir() {
        let root = tempfile::tempdir().unwrap();
        let deep = root.path().join("target/a/b/c/d/e");
        let stale = root.path().join("node_modules/p");
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::create_dir_all(&stale).unwrap();
        std::fs::write(root.path().join("Cargo.toml"), "").unwrap();
        at(&stale, 50);
        at(&root.path().join("node_modules"), 50);
        let since = SystemTime::UNIX_EPOCH + Duration::from_secs(100);

        let (counts, newest) = churn(root.path(), Some(since));

        assert_eq!(counts, HashMap::from([("target/".to_owned(), 4)]));
        assert!(newest > Some(since));
        assert!(churn(root.path(), None).0.is_empty());
    }
}
