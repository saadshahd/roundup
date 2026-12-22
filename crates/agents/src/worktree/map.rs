use std::collections::HashMap;
use std::path::Path;

use super::Git;

impl Git {
    pub fn tracked_lines(&self, project: &Path) -> Result<Vec<(String, u64)>, String> {
        if self.remote()?.is_some() {
            return Err("the Project map reads a Project folder on this Mac".into());
        }
        let git = self.bounded();
        let listed = git.output(project, &["--no-optional-locks", "ls-files", "-z"], None)?;
        if !listed.status.success() {
            let stderr = String::from_utf8_lossy(&listed.stderr);
            return Err(if stderr.contains("not a git repository") {
                "the Project folder is not a git repository".into()
            } else {
                stderr.trim().to_owned()
            });
        }
        // `git grep` exits 1 when no file has a line, which is no failure.
        let counted = git.output(
            project,
            &["--no-optional-locks", "grep", "-c", "-I", "-z", "-e", ""],
            None,
        )?;
        if !counted.status.success() && counted.status.code() != Some(1) {
            return Err(String::from_utf8_lossy(&counted.stderr).trim().to_owned());
        }
        let counted = String::from_utf8_lossy(&counted.stdout);
        let lines = parse_counts(&counted);
        let mut files: Vec<(String, u64)> = Vec::new();
        for path in String::from_utf8_lossy(&listed.stdout).split('\0') {
            if path.is_empty() || files.last().is_some_and(|(last, _)| last == path) {
                continue;
            }
            let Ok(meta) = std::fs::symlink_metadata(project.join(path)) else {
                continue;
            };
            let count = if meta.is_file() {
                lines.get(path).copied().unwrap_or(0)
            } else {
                0
            };
            files.push((path.to_owned(), count));
        }
        Ok(files)
    }
}

fn parse_counts(text: &str) -> HashMap<&str, u64> {
    let mut counts = HashMap::new();
    let mut rest = text;
    while let Some((path, after)) = rest.split_once('\0') {
        let (count, next) = after.split_once('\n').unwrap_or((after, ""));
        if let Ok(count) = count.parse() {
            counts.insert(path, count);
        }
        rest = next;
    }
    counts
}
