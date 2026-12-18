use std::collections::HashMap;
use std::path::Path;
use std::time::{Duration, Instant, SystemTime};

use walkdir::WalkDir;

pub(crate) type DirCounts = HashMap<String, u64>;

const DEPTH: usize = 4;
const WINDOW: Duration = Duration::from_secs(10);
const BUDGET: Duration = Duration::from_millis(500);

pub(crate) fn churn(root: &Path, now: SystemTime) -> DirCounts {
    let started = Instant::now();
    let mut counts = DirCounts::new();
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
        let changed = entry
            .metadata()
            .ok()
            .and_then(|meta| meta.modified().ok())
            .and_then(|at| now.duration_since(at).ok())
            .is_some_and(|age| age <= WINDOW);
        if changed && let Some(dir) = top_dir(root, entry.path()) {
            *counts.entry(dir).or_default() += 1;
        }
    }
    counts
}

fn top_dir(root: &Path, path: &Path) -> Option<String> {
    let top = path.strip_prefix(root).ok()?.components().next()?;
    Some(format!("{}/", top.as_os_str().to_string_lossy()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn age(path: &Path, by: Duration) {
        std::fs::File::open(path)
            .unwrap()
            .set_modified(SystemTime::now() - by)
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
        age(&stale, Duration::from_secs(3600));
        age(&root.path().join("node_modules"), Duration::from_secs(3600));

        let counts = churn(root.path(), SystemTime::now());

        assert_eq!(counts, HashMap::from([("target/".to_owned(), 4)]));
    }
}
