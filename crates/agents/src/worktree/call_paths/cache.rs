use std::path::{Path, PathBuf};
use std::process::Stdio;

use super::super::Git;

const KEEP: usize = 4;
const MARKER: &str = "complete";

impl Git {
    pub(super) fn export_commit(
        &self,
        repo: &Path,
        commit: &str,
        cache: &Path,
    ) -> Result<PathBuf, String> {
        let root = cache.join("call-paths");
        std::fs::create_dir_all(&root).map_err(|err| err.to_string())?;
        for entry in std::fs::read_dir(&root)
            .map_err(|err| err.to_string())?
            .flatten()
        {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            if name.starts_with(".tmp-")
                || (!entry.path().join(MARKER).exists() && name != commit && name != "target")
            {
                let _ = std::fs::remove_dir_all(entry.path());
            }
        }
        let entry = root.join(commit);
        if entry.join(MARKER).exists() {
            let _ = std::fs::write(entry.join(MARKER), "");
            return Ok(entry);
        }
        let _ = std::fs::remove_dir_all(&entry);
        let tmp = root.join(format!(".tmp-{commit}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        std::fs::create_dir_all(&tmp).map_err(|err| err.to_string())?;
        self.archive(repo, commit, &tmp)?;
        std::fs::write(tmp.join(MARKER), "").map_err(|err| err.to_string())?;
        std::fs::rename(&tmp, &entry).map_err(|err| err.to_string())?;
        let mut kept: Vec<_> = std::fs::read_dir(&root)
            .map_err(|err| err.to_string())?
            .flatten()
            .filter_map(|e| {
                let time = e.path().join(MARKER).metadata().ok()?.modified().ok()?;
                Some((time, e.path()))
            })
            .collect();
        kept.sort();
        while kept.len() > KEEP {
            let (_, oldest) = kept.remove(0);
            let _ = std::fs::remove_dir_all(oldest);
        }
        Ok(entry)
    }

    pub(super) fn archive(&self, repo: &Path, commit: &str, dest: &Path) -> Result<(), String> {
        let mut archive = rpc::busy::command(self.program("git"))
            .env("PATH", &self.path)
            .current_dir(repo)
            .args(["archive", "--format=tar", commit])
            .stdout(Stdio::piped())
            .spawn()
            .map_err(super::super::git_spawn_error)?;
        let status = rpc::busy::command("tar")
            .arg("-x")
            .arg("-C")
            .arg(dest)
            .stdin(archive.stdout.take().ok_or("no archive output")?)
            .status()
            .map_err(|err| err.to_string())?;
        let made = archive.wait().map_err(|err| err.to_string())?;
        if status.success() && made.success() {
            Ok(())
        } else {
            Err(format!("could not export {commit}"))
        }
    }
}

pub(super) fn prune_targets(targets: &Path, current: &[&str]) {
    for commit in current {
        let _ = std::fs::create_dir_all(targets.join(commit));
        let _ = std::fs::write(targets.join(commit).join(MARKER), "");
    }
    let mut kept: Vec<_> = std::fs::read_dir(targets)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| {
            Some((
                e.path().join(MARKER).metadata().ok()?.modified().ok()?,
                e.path(),
            ))
        })
        .collect();
    kept.sort();
    while kept.len() > KEEP {
        let _ = std::fs::remove_dir_all(kept.remove(0).1);
    }
}

pub(super) fn link_dependencies(tree: &Path, export: &Path) -> bool {
    let mut linked = false;
    let mut stack = vec![(tree.to_owned(), 0)];
    while let Some((dir, depth)) = stack.pop() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let name = entry.file_name();
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            if name == ".git" || name == "target" || !(kind.is_dir() || entry.path().is_dir()) {
                continue;
            }
            if name == "node_modules" {
                let rel = entry
                    .path()
                    .strip_prefix(tree)
                    .map(Path::to_owned)
                    .unwrap_or_default();
                let link = export.join(&rel);
                let same = std::fs::read_link(&link).is_ok_and(|to| to == entry.path());
                if !same {
                    let _ = std::fs::remove_dir_all(&link);
                    let _ = std::fs::remove_file(&link);
                    if let Some(parent) = link.parent() {
                        let _ = std::fs::create_dir_all(parent);
                    }
                    let _ = std::os::unix::fs::symlink(entry.path(), &link);
                }
                linked = true;
            } else if depth < 4 {
                stack.push((entry.path(), depth + 1));
            }
        }
    }
    linked
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gp13423a_a_missing_git_names_git_on_every_path_command_archive() {
        let empty = tempfile::tempdir().unwrap();
        let mut git = Git::from_env();
        git.path = empty.path().into();
        let dest = tempfile::tempdir().unwrap();
        let err = git.archive(dest.path(), "HEAD", dest.path()).unwrap_err();
        assert!(err.contains("git") && err.contains("not found"), "{err}");
        assert_eq!(std::fs::read_dir(dest.path()).unwrap().count(), 0);
    }
}
