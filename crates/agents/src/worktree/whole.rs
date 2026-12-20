//! HW11347: a new Worktree is whole before its Agent starts.

use std::path::Path;

use super::Git;

impl Git {
    pub(super) fn ensure_whole(&self, folder: &Path) -> Result<(), String> {
        let git_dir = self.run(folder, &["rev-parse", "--absolute-git-dir"])?;
        let git_dir = Path::new(&git_dir);
        if !self.exists(&git_dir.join("index")) {
            return Err("the new Worktree has no index".into());
        }
        if self.exists(&git_dir.join("index.lock")) {
            return Err("the new Worktree's index is locked".into());
        }
        if self.exists(&git_dir.join("locked")) {
            return Err("the new Worktree is still locked".into());
        }
        let status = self.run_raw(folder, &["status", "--porcelain", "--untracked-files=no"])?;
        if status
            .lines()
            .any(|line| line.get(..2).is_some_and(|code| code.contains('D')))
        {
            return Err("the new Worktree lacks files of its commit".into());
        }
        Ok(())
    }

    pub(super) fn clear_empty_index_lock(&self, folder: &Path) {
        if !matches!(self.remote(), Ok(None)) {
            return;
        }
        let Ok(git_dir) = self.run(folder, &["rev-parse", "--absolute-git-dir"]) else {
            return;
        };
        let lock = Path::new(&git_dir).join("index.lock");
        if std::fs::metadata(&lock).is_ok_and(|meta| meta.len() == 0) {
            let _ = std::fs::remove_file(lock);
        }
    }
}
