//! AF8717b: the work of an Agent's folder, kept as a ref outside `refs/heads/` before the folder goes.

use std::path::Path;
use std::process::Stdio;

use rpc::RpcError;

use super::{Git, Worktree, failed};

/// The ref holding an Agent's saved work.
pub fn saved_ref(id: &str) -> String {
    format!("refs/roundup/saved/{id}")
}

/// The ref holding what the Agent had staged, so a restore stages the same files.
fn staged_ref(id: &str) -> String {
    format!("refs/roundup/saved-index/{id}")
}

impl Git {
    /// Save every commit the Base lacks and the staged, unstaged and new files git does not
    /// ignore, as one commit on top of them. Ignored files are not saved. The folder's own index
    /// and files stay as they are. An Agent whose work is all on its Base saves no ref.
    /// AF8717j: the files are read through a temporary index against the repository itself, so a
    /// conflict, a lock, a detached HEAD or a folder git no longer lists never fails the save; the
    /// commit's parents are the folder's HEAD and every other tip it does not hold.
    pub fn save_work(&self, project: &Path, worktree: &Worktree) -> Result<bool, RpcError> {
        if worktree.adopted {
            return Ok(false);
        }
        let (dirty, ahead) = self.unlanded(project, worktree)?;
        let id = worktree.agent_key();
        if dirty == 0 && ahead == 0 {
            // With the folder gone, `unlanded` cannot see its work: only a folder that is there
            // and clean makes an earlier save stale.
            if self.exists(&worktree.path) {
                self.delete_saved_refs(project, &id)?;
            }
            return Ok(false);
        }
        let tips = self.tips(project, worktree)?;
        let listed = self.listed_at(project, &worktree.path)?;
        if !self.exists(&worktree.path) {
            // A save made while the folder was there holds its tips and its files: keep it.
            let saved = self.reference(project, &saved_ref(&id))?;
            let kept = saved.is_some()
                && tips.iter().all(|tip| {
                    self.run(
                        project,
                        &["merge-base", "--is-ancestor", tip, &saved_ref(&id)],
                    )
                    .is_ok()
                });
            if !kept {
                let commit = match tips.as_slice() {
                    [] => return Ok(false),
                    [tip] => tip.clone(),
                    [first, rest @ ..] => {
                        let tree = format!("{first}^{{tree}}");
                        let mut args = vec!["commit-tree", tree.as_str(), "-p", first.as_str()];
                        for tip in rest {
                            args.extend(["-p", tip.as_str()]);
                        }
                        args.extend(["-m", "roundup saved commits"]);
                        self.scratch(project, project, None, &args)?
                    }
                };
                self.run(project, &["update-ref", &saved_ref(&id), &commit])
                    .map_err(failed)?;
                let _ = self.run(project, &["update-ref", "-d", &staged_ref(&id)]);
            }
            return Ok(true);
        }
        let head = match listed.as_ref().and_then(|entry| entry.head.clone()) {
            Some(head) => head,
            None => match tips.first() {
                Some(tip) => tip.clone(),
                None => self
                    .commit(project, &worktree.base)?
                    .ok_or_else(|| failed("no commit to save the folder on"))?,
            },
        };
        let index = tempfile::NamedTempFile::new().map_err(failed)?;
        let common = self
            .run(
                project,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .map_err(failed)?;
        let files = |args: &[&str]| {
            self.scratch(&worktree.path, Path::new(&common), Some(index.path()), args)
        };
        files(&["read-tree", &head])?;
        files(&["add", "-A"])?;
        let tree = files(&["write-tree"])?;
        // The folder's own index, as the Agent staged it; one git cannot write (a conflict) or
        // read (no registration) leaves nothing staged.
        let staged = if listed.is_some() && worktree.path.join(".git").exists() {
            self.run(&worktree.path, &["write-tree"]).ok()
        } else {
            None
        };
        let mut parents = vec![head.clone()];
        for tip in &tips {
            if !parents.contains(tip)
                && self
                    .run(project, &["merge-base", "--is-ancestor", tip, &head])
                    .is_err()
            {
                parents.push(tip.clone());
            }
        }
        let mut args = vec!["commit-tree", tree.as_str()];
        for parent in &parents {
            args.extend(["-p", parent.as_str()]);
        }
        args.extend(["-m", "roundup saved work"]);
        let commit = self.scratch(project, project, None, &args)?;
        match staged {
            Some(staged) => {
                let staged = self.scratch(
                    project,
                    project,
                    None,
                    &[
                        "commit-tree",
                        &staged,
                        "-p",
                        &head,
                        "-m",
                        "roundup saved index",
                    ],
                )?;
                self.run(project, &["update-ref", &staged_ref(&id), &staged])
                    .map_err(failed)?;
            }
            None => {
                let _ = self.run(project, &["update-ref", "-d", &staged_ref(&id)]);
            }
        }
        self.run(project, &["update-ref", &saved_ref(&id), &commit])
            .map_err(failed)?;
        Ok(true)
    }

    pub fn carry_saved(
        &self,
        project: &Path,
        from: &Path,
        old_key: &str,
        new_key: &str,
    ) -> Result<bool, RpcError> {
        if self.reference(from, &saved_ref(old_key))?.is_none() {
            return Ok(false);
        }
        let source = from.to_string_lossy();
        let mut pairs = vec![format!("{}:{}", saved_ref(old_key), saved_ref(new_key))];
        if self.reference(from, &staged_ref(old_key))?.is_some() {
            pairs.push(format!("+{}:{}", staged_ref(old_key), staged_ref(new_key)));
        }
        let mut args = vec!["fetch", "--no-tags", source.as_ref()];
        args.extend(pairs.iter().map(String::as_str));
        self.run(project, &args).map_err(failed)?;
        Ok(true)
    }

    pub fn drop_saved(&self, project: &Path, key: &str) -> Result<(), RpcError> {
        self.delete_saved_refs(project, key)
    }

    /// AF8798: a save the folder was made from, or one the Base has caught up with, holds nothing.
    fn delete_saved_refs(&self, project: &Path, id: &str) -> Result<(), RpcError> {
        for reference in [saved_ref(id), staged_ref(id)] {
            if self.reference(project, &reference)?.is_none() {
                continue;
            }
            self.run(project, &["update-ref", "-d", &reference])
                .map_err(failed)?;
        }
        Ok(())
    }

    /// One `git` in `dir` against the repository `git_dir`, with `index` as its index when given,
    /// committing as roundup.
    fn scratch(
        &self,
        dir: &Path,
        git_dir: &Path,
        index: Option<&Path>,
        args: &[&str],
    ) -> Result<String, RpcError> {
        let mut command = rpc::busy::command("git");
        command
            .current_dir(dir)
            .env("PATH", &self.path)
            .env("GIT_AUTHOR_NAME", "roundup")
            .env("GIT_AUTHOR_EMAIL", "roundup@localhost")
            .env("GIT_COMMITTER_NAME", "roundup")
            .env("GIT_COMMITTER_EMAIL", "roundup@localhost")
            .args(args)
            .stdin(Stdio::null());
        if let Some(index) = index {
            command
                .env("GIT_DIR", git_dir)
                .env("GIT_WORK_TREE", dir)
                .env("GIT_INDEX_FILE", index);
        }
        let output = command.output().map_err(failed)?;
        if !output.status.success() {
            return Err(failed(String::from_utf8_lossy(&output.stderr).trim()));
        }
        Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
    }

    /// AF8717e: an ended Agent's folder and branch go, its work saved first when the Base lacks
    /// any of it. The deleting of the set-aside directory is the caller's, after the reply.
    /// `None` when there was no folder to release (adopted, prepared or already gone).
    pub fn release_ended(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<Option<std::path::PathBuf>, RpcError> {
        if worktree.adopted
            || self.is_enrolled(&worktree.path)
            || !worktree.path.try_exists().map_err(failed)?
        {
            return Ok(None);
        }
        self.remove_aside(project, worktree, false)
    }

    /// AF8717e, AF8717i: an Agent resumed without a folder gets one at its recorded path: from
    /// its saved work, else from its recorded branch, else fresh from the Base on the branch
    /// roundup makes. git's stale record of the gone folder is dropped first.
    pub fn make_again(&self, project: &Path, worktree: &Worktree) -> Result<(), RpcError> {
        if self.never_removes(worktree) || worktree.path.try_exists().map_err(failed)? {
            return Ok(());
        }
        self.forget_gone(project, worktree)?;
        if self.restore_saved(project, worktree)? {
            return Ok(());
        }
        let path = worktree.path.to_string_lossy();
        let (branch, start) = self.branch_for(project, worktree)?;
        let short = branch.trim_start_matches("refs/heads/");
        let args: Vec<&str> = match &start {
            Some(base) => vec!["worktree", "add", "-b", short, &path, base],
            None => vec!["worktree", "add", &path, short],
        };
        self.add_or_clean(project, worktree, &args)?;
        if start.is_some() {
            self.record_made(project, worktree, &branch)?;
        }
        Ok(())
    }

    /// SF8878b: a `worktree add` killed at its bound leaves a half tree, locked as initializing;
    /// the folder was absent before, so what the add left is dropped and the next call makes it.
    fn add_or_clean(
        &self,
        project: &Path,
        worktree: &Worktree,
        args: &[&str],
    ) -> Result<(), RpcError> {
        let Err(err) = self.run(project, args) else {
            return Ok(());
        };
        // The clean-up gets the default budget, not what the killed add left of a short one.
        let after = self
            .clone()
            .with_bound(self.bound.max(super::BOUND))
            .renewed();
        let entry = after.listed_at(project, &worktree.path)?;
        after.drop_worktree(project, &worktree.path, entry.as_ref())?;
        Err(failed(err))
    }

    /// The branch a folder made again goes on: the recorded one while it exists, else the one
    /// roundup made, else a new one roundup makes from the Base, which is then the start returned.
    fn branch_for(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<(String, Option<String>), RpcError> {
        let recorded = format!("refs/heads/{}", worktree.branch);
        if self.reference(project, &recorded)?.is_some() {
            return Ok((recorded, None));
        }
        let made = self.made_branch(project, worktree)?;
        let own =
            made.unwrap_or_else(|| format!("refs/heads/roundup/agent-{}", worktree.agent_key()));
        if self.reference(project, &own)?.is_some() {
            return Ok((own, None));
        }
        Ok((own, Some(worktree.base.clone())))
    }

    /// Drop git's record of a folder that is gone, lock and all, so a folder can be made there.
    fn forget_gone(&self, project: &Path, worktree: &Worktree) -> Result<(), RpcError> {
        let entry = self.listed_at(project, &worktree.path)?;
        self.drop_worktree(project, &worktree.path, entry.as_ref())
    }

    /// AF8717c: make the folder again at the recorded path from the saved work: the commits, then
    /// every saved file as an unstaged change. `false` when no work was saved. The folder goes on
    /// the recorded branch, else the branch roundup makes, moved to the saved HEAD when that holds
    /// the branch; a branch the saved HEAD does not hold stays as it is and the folder is detached.
    pub fn restore_saved(&self, project: &Path, worktree: &Worktree) -> Result<bool, RpcError> {
        let id = worktree.agent_key();
        let saved = saved_ref(&id);
        if self.reference(project, &saved)?.is_none() {
            return Ok(false);
        }
        if worktree.path.try_exists().map_err(failed)? {
            return Ok(true);
        }
        self.forget_gone(project, worktree)?;
        let subject = self
            .run(project, &["log", "-1", "--format=%s", &saved])
            .map_err(failed)?;
        // A saved commit roundup wrote sits on the folder's HEAD, its first parent.
        let wrapped = subject == "roundup saved work";
        let head = if wrapped || subject == "roundup saved commits" {
            format!("{saved}^")
        } else {
            saved.clone()
        };
        let staged = staged_ref(&id);
        let staged = (wrapped && self.reference(project, &staged)?.is_some()).then_some(staged);
        let (branch, start) = self.branch_for(project, worktree)?;
        let short = branch.trim_start_matches("refs/heads/");
        let path = worktree.path.to_string_lossy();
        let holds = start.is_some()
            || self
                .run(project, &["merge-base", "--is-ancestor", &branch, &head])
                .is_ok();
        let args: Vec<&str> = if holds {
            vec!["worktree", "add", "-B", short, &path, &head]
        } else {
            vec!["worktree", "add", "--detach", &path, &head]
        };
        self.add_or_clean(project, worktree, &args)?;
        if start.is_some() {
            self.record_made(project, worktree, &branch)?;
        }
        if wrapped {
            self.run(
                &worktree.path,
                &[
                    "restore",
                    &format!("--source={saved}"),
                    "--worktree",
                    "--staged",
                    "--",
                    ".",
                ],
            )
            .map_err(failed)?;
        }
        match staged {
            Some(staged) => self
                .run(
                    &worktree.path,
                    &[
                        "restore",
                        &format!("--source={staged}"),
                        "--staged",
                        "--",
                        ".",
                    ],
                )
                .map_err(failed)?,
            None => self.run(&worktree.path, &["reset", "-q"]).map_err(failed)?,
        };
        self.delete_saved_refs(project, &id)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::process::Command;
    use std::sync::atomic::{AtomicBool, Ordering};

    fn git(dir: &Path, args: &[&str]) -> String {
        let out = Command::new("git")
            .current_dir(dir)
            .args(args)
            .output()
            .unwrap();
        assert!(out.status.success(), "{args:?}");
        String::from_utf8_lossy(&out.stdout).trim().to_owned()
    }

    fn fixture() -> (tempfile::TempDir, Git, Worktree) {
        let dir = tempfile::tempdir().unwrap();
        let git_ = Git::from_env();
        for args in [
            &["init", "-q", "-b", "main"][..],
            &["config", "user.email", "t@example.com"],
            &["config", "user.name", "T"],
        ] {
            git(dir.path(), args);
        }
        std::fs::write(dir.path().join(".gitignore"), "target\n").unwrap();
        std::fs::write(dir.path().join("a"), "base\n").unwrap();
        std::fs::write(dir.path().join("b"), "base\n").unwrap();
        git(dir.path(), &["add", "."]);
        git(dir.path(), &["commit", "-qm", "base"]);
        std::fs::write(dir.path().join(".heads"), heads(dir.path())).unwrap();
        let plan = git_.plan(dir.path(), "af8717").unwrap();
        let worktree = git_.provision(dir.path(), &plan).unwrap();
        (dir, git_, worktree)
    }

    fn heads(dir: &Path) -> String {
        git(dir, &["for-each-ref", "refs/heads"])
    }

    #[test]
    fn af8717b_removal_saves_commits_edits_and_new_files_not_ignored_ones() {
        let (dir, git_, w) = fixture();
        let before = git(dir.path(), &["rev-parse", "HEAD"]);
        for n in ["one", "two"] {
            std::fs::write(w.path.join(n), n).unwrap();
            git(&w.path, &["add", n]);
            git(&w.path, &["commit", "-qm", n]);
        }
        std::fs::write(w.path.join("a"), "staged\n").unwrap();
        git(&w.path, &["add", "a"]);
        std::fs::write(w.path.join("b"), "unstaged\n").unwrap();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        std::fs::create_dir(w.path.join("target")).unwrap();
        std::fs::write(w.path.join("target/big"), "x").unwrap();
        assert!(git_.save_work(dir.path(), &w).unwrap());
        let saved = saved_ref("af8717");
        assert_eq!(
            git(
                dir.path(),
                &["rev-list", "--count", &format!("{before}..{saved}")]
            ),
            "3"
        );
        let files = git(dir.path(), &["ls-tree", "-r", "--name-only", &saved]);
        assert!(
            files.lines().any(|f| f == "new") && !files.contains("target/"),
            "{files}"
        );
        assert_eq!(git(dir.path(), &["show", &format!("{saved}:a")]), "staged");
        assert_eq!(
            git(dir.path(), &["show", &format!("{saved}:b")]),
            "unstaged"
        );
        assert_eq!(git(&w.path, &["status", "--porcelain"]).lines().count(), 3);
    }

    #[test]
    fn af8717c_restore_returns_the_same_files_after_the_delete() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("one"), "one").unwrap();
        git(&w.path, &["add", "one"]);
        git(&w.path, &["commit", "-qm", "one"]);
        std::fs::write(w.path.join("a"), "edit\n").unwrap();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        std::fs::remove_file(w.path.join("b")).unwrap();
        std::fs::create_dir(w.path.join("target")).unwrap();
        std::fs::write(w.path.join("target/big"), "x").unwrap();
        let log = git(&w.path, &["log", "--format=%H", "main..HEAD"]);
        let status = git(&w.path, &["status", "--porcelain"]);
        let main = git(dir.path(), &["rev-parse", "main"]);
        let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        assert!(git_.restore_saved(dir.path(), &w).unwrap());
        assert_eq!(git(&w.path, &["log", "--format=%H", "main..HEAD"]), log);
        assert_eq!(git(&w.path, &["status", "--porcelain"]), status);
        assert_eq!(std::fs::read_to_string(w.path.join("a")).unwrap(), "edit\n");
        assert_eq!(
            std::fs::read_to_string(w.path.join("new")).unwrap(),
            "new\n"
        );
        assert!(!w.path.join("target").exists());
        assert_eq!(git(dir.path(), &["rev-parse", "main"]), main);
    }

    #[test]
    fn af8717b_a_failed_save_deletes_nothing() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let git_dir = git(&w.path, &["rev-parse", "--git-path", "objects"]);
        let objects = w.path.join(git_dir);
        let objects = if objects.exists() {
            objects
        } else {
            dir.path().join(".git/objects")
        };
        let mut perms = std::fs::metadata(&objects).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o500);
        std::fs::set_permissions(&objects, perms.clone()).unwrap();
        let result = git_.remove_aside(dir.path(), &w, false);
        std::os::unix::fs::PermissionsExt::set_mode(&mut perms, 0o700);
        std::fs::set_permissions(&objects, perms).unwrap();
        if result.is_ok() {
            // Running as a user the mode does not bind (root): nothing to prove.
            return;
        }
        assert!(w.path.join("new").exists());
        assert!(heads(dir.path()).contains("roundup/agent-af8717"));
    }

    fn locked<T>(path: &Path, run: impl FnOnce() -> T) -> T {
        use std::os::unix::fs::PermissionsExt;
        let mut perms = std::fs::metadata(path).unwrap().permissions();
        perms.set_mode(0o500);
        std::fs::set_permissions(path, perms.clone()).unwrap();
        let out = run();
        perms.set_mode(0o700);
        std::fs::set_permissions(path, perms).unwrap();
        out
    }

    #[test]
    fn rm9142a_a_failed_delete_is_told_apart_from_a_failed_save() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let saved = AtomicBool::new(false);
        let result = locked(w.path.parent().unwrap(), || {
            git_.remove_aside_tracked(dir.path(), &w, false, &saved)
        });
        if result.is_ok() {
            // Running as a user the mode does not bind (root): nothing to prove.
            return;
        }
        assert!(saved.load(Ordering::Relaxed));
    }

    #[test]
    fn rm9142a_a_failed_save_is_not_marked_saved() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let saved = AtomicBool::new(false);
        let result = locked(&dir.path().join(".git/objects"), || {
            git_.remove_aside_tracked(dir.path(), &w, false, &saved)
        });
        if result.is_ok() {
            return;
        }
        assert!(!saved.load(Ordering::Relaxed));
    }

    #[test]
    fn af8717b_the_branch_list_is_clean_after_removal() {
        let (dir, git_, w) = fixture();
        let heads_before = std::fs::read_to_string(dir.path().join(".heads")).unwrap();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
        assert!(!w.path.exists());
        assert!(git(dir.path(), &["rev-parse", &saved_ref("af8717")]).len() >= 40);
        assert_eq!(git(dir.path(), &["branch", "--list", "roundup/*"]), "");
        assert_eq!(heads(dir.path()), heads_before);
        super::super::delete_aside(&aside).unwrap();
    }

    #[test]
    fn af8717l_remove_deletes_the_agent_branch_when_no_record_exists() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("one"), "one").unwrap();
        git(&w.path, &["add", "one"]);
        git(&w.path, &["commit", "-qm", "one"]);
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let tip = git(&w.path, &["rev-parse", "HEAD"]);
        git(
            dir.path(),
            &["update-ref", "--no-deref", "-d", "refs/roundup/made/af8717"],
        );
        let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        assert_eq!(
            heads(dir.path()),
            std::fs::read_to_string(dir.path().join(".heads")).unwrap()
        );
        assert!(git_.restore_saved(dir.path(), &w).unwrap());
        assert_eq!(git(dir.path(), &["rev-parse", "roundup/agent-af8717"]), tip);
    }

    #[test]
    fn af8717l_remove_keeps_an_unrecorded_branch_whose_tip_differs_from_the_saved_tip() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        git(
            dir.path(),
            &["update-ref", "--no-deref", "-d", "refs/roundup/made/af8717"],
        );
        std::fs::write(w.path.join("zero"), "zero").unwrap();
        git(&w.path, &["add", "zero"]);
        git(&w.path, &["commit", "-qm", "zero"]);
        git(&w.path, &["checkout", "-q", "--detach"]);
        std::fs::write(w.path.join("one"), "one").unwrap();
        git(&w.path, &["add", "one"]);
        git(&w.path, &["commit", "-qm", "one"]);
        let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        assert!(heads(dir.path()).contains("roundup/agent-af8717"));
        assert_eq!(git(dir.path(), &["for-each-ref", "refs/roundup/made"]), "");
    }

    #[test]
    fn af8717e_an_ended_agent_on_its_base_loses_its_folder() {
        let (dir, git_, w) = fixture();
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        assert!(!w.path.exists());
        assert_eq!(git(dir.path(), &["branch", "--list", "roundup/*"]), "");
        assert_eq!(
            git(dir.path(), &["for-each-ref", "refs/roundup/saved"]),
            "",
            "nothing is saved"
        );
    }

    #[test]
    fn af8717e_resume_makes_the_folder_again_from_saved_work() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        git_.make_again(dir.path(), &w).unwrap();
        assert_eq!(
            std::fs::read_to_string(w.path.join("new")).unwrap(),
            "new\n"
        );
        git_.verify_resumable(dir.path(), &w).unwrap();
    }

    #[test]
    fn af8717e_resume_without_saved_work_makes_a_fresh_folder() {
        let (dir, git_, w) = fixture();
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        git_.make_again(dir.path(), &w).unwrap();
        assert_eq!(git(&w.path, &["status", "--porcelain"]), "");
        git_.verify_resumable(dir.path(), &w).unwrap();
    }

    #[test]
    fn af8717j_remove_deletes_the_branch_roundup_made_under_any_name() {
        let (dir, git_, _) = fixture();
        git(dir.path(), &["branch", "kept"]);
        let on = |id: &str, branch: &str| {
            let plan = git_.plan_on(dir.path(), id, Some(branch)).unwrap();
            git_.provision(dir.path(), &plan).unwrap()
        };
        for w in [on("made", "chosen"), on("kept", "kept")] {
            let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
            super::super::delete_aside(&aside).unwrap();
        }
        assert_eq!(git(dir.path(), &["branch", "--list", "chosen"]), "");
        assert_eq!(git(dir.path(), &["branch", "--list", "kept"]), "kept");
    }

    #[test]
    fn af8717n_a_deleted_branch_leaves_no_config_section() {
        let (dir, git_, _) = fixture();
        git(dir.path(), &["branch", "kept"]);
        let on = |id: &str, branch: &str| {
            let plan = git_.plan_on(dir.path(), id, Some(branch)).unwrap();
            git_.provision(dir.path(), &plan).unwrap()
        };
        let worktrees = [on("made", "chosen"), on("kept", "kept")];
        for name in ["chosen", "kept"] {
            git(
                dir.path(),
                &["config", &format!("branch.{name}.remote"), "."],
            );
        }
        for w in worktrees {
            let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
            super::super::delete_aside(&aside).unwrap();
        }
        assert_eq!(
            git(dir.path(), &["config", "--get-regexp", "^branch\\."]),
            "branch.kept.remote ."
        );
    }

    fn ref_exists(dir: &Path, reference: &str) -> bool {
        !git(dir, &["for-each-ref", reference]).is_empty()
    }

    #[test]
    fn af8798_resume_deletes_the_saved_refs() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("a"), "staged\n").unwrap();
        git(&w.path, &["add", "a"]);
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        assert!(ref_exists(dir.path(), &saved_ref("af8717")));
        assert!(ref_exists(dir.path(), &staged_ref("af8717")));
        git_.make_again(dir.path(), &w).unwrap();
        assert_eq!(git(&w.path, &["status", "--porcelain"]), "M  a");
        assert!(!ref_exists(dir.path(), &saved_ref("af8717")));
        assert!(!ref_exists(dir.path(), &staged_ref("af8717")));
    }

    #[test]
    fn af8798_a_second_resume_makes_a_fresh_folder() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        git_.make_again(dir.path(), &w).unwrap();
        git(&w.path, &["add", "new"]);
        git(&w.path, &["commit", "-qm", "new"]);
        git(dir.path(), &["merge", "-q", "--ff-only", &w.branch]);
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        git_.make_again(dir.path(), &w).unwrap();
        assert_eq!(git(&w.path, &["status", "--porcelain"]), "");
        assert_eq!(
            git(&w.path, &["rev-parse", "HEAD"]),
            git(dir.path(), &["rev-parse", "main"])
        );
    }

    #[test]
    fn af8798_an_empty_save_deletes_stale_refs() {
        let (dir, git_, w) = fixture();
        let head = git(dir.path(), &["rev-parse", "HEAD"]);
        for reference in [saved_ref("af8717"), staged_ref("af8717")] {
            git(dir.path(), &["update-ref", &reference, &head]);
        }
        assert!(!git_.save_work(dir.path(), &w).unwrap());
        assert!(!ref_exists(dir.path(), &saved_ref("af8717")));
        assert!(!ref_exists(dir.path(), &staged_ref("af8717")));
    }

    struct Full;

    impl super::super::sweep::Volume for Full {
        fn free_bytes(&self) -> std::io::Result<u64> {
            Ok(0)
        }
    }

    #[test]
    fn sf8878a_a_live_second_holder_keeps_the_folder() {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        git_.set_occupied(std::slice::from_ref(&w.path));
        assert!(git_.release_ended(dir.path(), &w).unwrap().is_none());
        assert!(git_.remove_aside(dir.path(), &w, false).unwrap().is_none());
        assert!(git_.remove_aside(dir.path(), &w, true).unwrap().is_none());
        let entry = super::super::sweep::Entry {
            id: "a".into(),
            worktree: w.clone(),
            last_active: 0,
            ended: true,
        };
        let (freed, failed) = git_.sweep_low_disk(dir.path(), &Full, 1, vec![entry]);
        assert!(freed.is_empty() && failed.is_empty());
        assert_eq!(
            std::fs::read_to_string(w.path.join("new")).unwrap(),
            "new\n"
        );
        assert!(ref_exists(dir.path(), &format!("refs/heads/{}", w.branch)));
        assert!(!ref_exists(dir.path(), "refs/roundup/saved"));
        git_.set_occupied(&[]);
        let aside = git_.release_ended(dir.path(), &w).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        assert!(!w.path.exists());
        assert!(ref_exists(dir.path(), &saved_ref("af8717")));
    }

    /// A `git` that makes the folder without its files, then outlasts any bound.
    fn slow_add() -> (tempfile::TempDir, Git) {
        let tools = tempfile::tempdir().unwrap();
        let real = String::from_utf8(
            Command::new("sh")
                .args(["-c", "command -v git"])
                .output()
                .unwrap()
                .stdout,
        )
        .unwrap();
        let wrapper = tools.path().join("git");
        std::fs::write(
            &wrapper,
            format!(
                "#!/bin/sh\nif [ \"$1 $2\" = \"worktree add\" ]; then\n\
                 shift 2; {real} worktree add --no-checkout \"$@\"; sleep 5; exit 1\nfi\n\
                 exec {real} \"$@\"\n",
                real = real.trim()
            ),
        )
        .unwrap();
        std::fs::set_permissions(
            &wrapper,
            std::os::unix::fs::PermissionsExt::from_mode(0o755),
        )
        .unwrap();
        let mut path = std::ffi::OsString::from(tools.path());
        path.push(":");
        path.push(std::env::var_os("PATH").unwrap());
        (tools, Git::with_path(path))
    }

    fn saved_and_gone() -> (tempfile::TempDir, Git, Worktree) {
        let (dir, git_, w) = fixture();
        std::fs::write(w.path.join("new"), "new\n").unwrap();
        let aside = git_.remove_aside(dir.path(), &w, false).unwrap().unwrap();
        super::super::delete_aside(&aside).unwrap();
        (dir, git_, w)
    }

    #[test]
    fn sf8878b_a_killed_remake_leaves_no_half_folder() {
        let (dir, git_, w) = saved_and_gone();
        let (_tools, slow) = slow_add();
        let killed = slow
            .with_bound(std::time::Duration::from_millis(500))
            .bounded();
        assert!(killed.make_again(dir.path(), &w).is_err());
        assert!(!w.path.exists());
        assert!(!git(dir.path(), &["worktree", "list"]).contains("agent-"));
        assert!(ref_exists(dir.path(), &saved_ref("af8717")));
        git_.make_again(dir.path(), &w).unwrap();
    }

    #[test]
    fn sf8878b_the_next_resume_remakes_the_folder() {
        let (dir, git_, w) = saved_and_gone();
        let (_tools, slow) = slow_add();
        let _ = slow
            .with_bound(std::time::Duration::from_millis(500))
            .bounded()
            .make_again(dir.path(), &w);
        git_.make_again(dir.path(), &w).unwrap();
        assert_eq!(
            std::fs::read_to_string(w.path.join("new")).unwrap(),
            "new\n"
        );
        assert_eq!(git(&w.path, &["status", "--porcelain"]), "?? new");
    }
}
