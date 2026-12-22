use std::path::{Path, PathBuf};

use rpc::RpcError;

use super::{Git, Provision, failed};

const FILL: std::time::Duration = std::time::Duration::from_secs(120);

impl Git {
    pub(crate) fn keeps_spares(&self) -> bool {
        !self.is_forked() && matches!(self.remote(), Ok(None))
    }

    /// The folder is added empty and filled outside the runner's lock, so a spawn's git writes
    /// never wait on it.
    pub(crate) fn add_spare(&self, project: &Path, path: &Path) -> Result<String, RpcError> {
        let commit = self.head(project)?;
        self.run(
            project,
            &[
                "worktree",
                "add",
                "--no-checkout",
                "--detach",
                &path.to_string_lossy(),
                &commit,
            ],
        )
        .map_err(failed)?;
        if let Err(err) = self.network(path, &["checkout", "--force", "--detach", &commit], FILL) {
            let _ = self.remove_spare(project, path);
            return Err(failed(err.message));
        }
        Ok(commit)
    }

    pub(crate) fn git_path(&self, project: &Path, name: &str) -> Result<String, RpcError> {
        self.run(project, &["rev-parse", "--git-path", name])
            .map_err(failed)
    }

    pub(crate) fn head(&self, project: &Path) -> Result<String, RpcError> {
        self.run(project, &["rev-parse", "HEAD"]).map_err(failed)
    }

    pub(crate) fn remove_spare(&self, project: &Path, path: &Path) -> Result<(), RpcError> {
        self.run(
            project,
            &["worktree", "remove", "--force", &path.to_string_lossy()],
        )
        .map(drop)
        .map_err(failed)
    }

    pub(crate) fn sync_spare(&self, path: &Path, commit: &str) -> Result<(), RpcError> {
        self.run(path, &["checkout", "--detach", commit])
            .map(drop)
            .map_err(failed)
    }

    pub(crate) fn spare_changes(
        &self,
        project: &Path,
        from: &str,
        to: &str,
    ) -> Option<Vec<String>> {
        let range = format!("{from}..{to}");
        let names = self
            .run(project, &["diff", "--name-only", "-z", &range])
            .ok()?;
        Some(
            names
                .split('\0')
                .filter(|name| !name.is_empty())
                .map(str::to_owned)
                .collect(),
        )
    }

    pub(super) fn take_spare(&self, plan: &Provision) -> Result<(), String> {
        self.run(&plan.worktree.path, &["checkout", &plan.worktree.branch])
            .map(drop)
    }

    pub(crate) fn retire_old_spares(
        &self,
        project: &Path,
        owned: &std::collections::HashSet<PathBuf>,
    ) {
        let roundup = project.join(".roundup");
        let folder = roundup.join("spares");
        let Ok(entries) = std::fs::read_dir(&folder) else {
            return;
        };
        let Ok(head) = self.head(project) else {
            return;
        };
        for path in entries.flatten().map(|entry| entry.path()) {
            if !path.is_dir()
                || owned.contains(&path)
                || !self.is_detached(&path)
                || !self.old_spare_is_clean(&path, &head)
            {
                continue;
            }
            let removed = self
                .run(project, &["worktree", "remove", &path.to_string_lossy()])
                .is_ok();
            if removed {
                let _ = std::fs::remove_file(path.with_extension("ready"));
            }
        }
        let _ = std::fs::remove_dir(&folder);
        let _ = std::fs::remove_dir(&roundup);
    }

    fn old_spare_is_clean(&self, path: &Path, base: &str) -> bool {
        let status = self.run(path, &["status", "--porcelain"]);
        let ahead = self.run(path, &["rev-list", "HEAD", "--not", base]);
        matches!((status, ahead), (Ok(status), Ok(ahead)) if status.is_empty() && ahead.is_empty())
    }

    pub(crate) fn is_detached(&self, path: &Path) -> bool {
        self.run(path, &["symbolic-ref", "-q", "HEAD"]).is_err()
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]

    use std::path::Path;
    use std::process::Command;

    use super::*;

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .current_dir(dir)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8(out.stdout).unwrap()
    }

    fn project() -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let project = dir.path().canonicalize().unwrap();
        git(&project, &["init", "-q", "-b", "main"]);
        std::fs::write(project.join("a.txt"), "a\n").unwrap();
        git(&project, &["add", "."]);
        git(&project, &["commit", "-q", "-m", "one"]);
        (dir, project)
    }

    #[test]
    fn wl8847c_a_spare_never_writes_the_exclude() {
        let (_dir, project) = project();
        let before = std::fs::read(project.join(".git/info/exclude")).ok();
        let outside = tempfile::tempdir().unwrap();
        Git::from_env()
            .add_spare(&project, &outside.path().join("spare-1"))
            .unwrap();
        assert_eq!(
            std::fs::read(project.join(".git/info/exclude")).ok(),
            before
        );
        assert_eq!(git(&project, &["status", "--porcelain"]), "");
    }
}
