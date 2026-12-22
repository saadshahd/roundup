//! A34/U4461, G9: taking a Worktree's folder and branch away. Removal first retains the folder
//! and the branch tip, so a failed commit of the Rail can put both back.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::LazyLock;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Sender, channel};

use rpc::RpcError;

use super::saved::saved_ref;
use super::{Git, Listed, Worktree, canonical_path, failed};

#[cfg(test)]
#[path = "../../tests/scenarios/g9.rs"]
mod g9;

impl Git {
    /// A34/U4461: retain chosen Worktrees (including dirty and ignored files) and branch tips until
    /// the coordinated SQLite commit succeeds. A failed git command can then be retried.
    pub(crate) fn prepare_removal(
        &self,
        project: &Path,
        worktrees: &[Worktree],
    ) -> Result<Removal, RpcError> {
        let mut removal = Removal {
            git: self.clone(),
            project: project.to_owned(),
            entries: Vec::new(),
            removed: false,
        };
        let result = (|| {
            for worktree in worktrees
                .iter()
                .filter(|worktree| !self.never_removes(worktree))
            {
                let (git, repo) = self.at(worktree.location.as_ref(), project);
                let tip = git.made_tip(&repo, worktree)?;
                // G2542d: an enrolled directory is never moved aside; only its branch goes.
                if git.is_enrolled(&worktree.path) {
                    removal.entries.push((worktree.clone(), tip, None));
                    continue;
                }
                // AF8717b: the work is saved before its directory is moved away, in either scope
                // (AF8717j: no work leaves unsaved).
                git.save_work(&repo, worktree)?;
                let backup = if worktree.path.try_exists().map_err(failed)? {
                    // AF8717j: whatever branch the folder is on, or none; a lock goes first.
                    git.unlock(&repo, &worktree.path)?;
                    // G9's one-second budget excludes copying ignored build output. A sibling
                    // backup stays on the Worktree's filesystem, including external Worktrees.
                    validate_directory(&worktree.path)?;
                    let backup = tempfile::Builder::new()
                        .prefix(".roundup-removal-")
                        .tempdir_in(
                            worktree
                                .path
                                .parent()
                                .ok_or_else(|| failed("Worktree has no parent"))?,
                        )
                        .map_err(failed)?;
                    let saved = backup.path().join("worktree");
                    // Record ownership before moving: even a partial source deletion after a
                    // completed cross-device copy must retain the complete backup.
                    removal.entries.push((worktree.clone(), tip, Some(backup)));
                    retain_directory(&worktree.path, &saved, rename_directory)?;
                    continue;
                } else {
                    None
                };
                removal.entries.push((worktree.clone(), tip, backup));
            }
            Ok(())
        })();
        if let Err(err) = result {
            removal.restore(self, project)?;
            return Err(err);
        }
        Ok(removal)
    }

    /// IA8643d, IA8643e: take the Worktree off git's list at once and leave its directory
    /// renamed beside it, for `delete_aside` to delete later. The repository's write turn holds
    /// for the rename's `worktree prune` and the branch's deletion, never for the directory's
    /// size. `discard` is the user's word on unlanded work. `None` when no directory was set aside.
    pub fn remove_aside(
        &self,
        project: &Path,
        worktree: &Worktree,
        discard: bool,
    ) -> Result<Option<PathBuf>, RpcError> {
        self.remove_aside_tracked(project, worktree, discard, &AtomicBool::new(false))
    }

    /// `remove_aside`, with `saved` set once the work is saved (or none is to be), so a caller
    /// that sees it fail can tell the save from the delete (RM9142a).
    pub fn remove_aside_tracked(
        &self,
        project: &Path,
        worktree: &Worktree,
        discard: bool,
        saved: &AtomicBool,
    ) -> Result<Option<PathBuf>, RpcError> {
        if self.never_removes(worktree) || self.is_occupied(&worktree.path) {
            return Ok(None);
        }
        saved.store(discard, Ordering::Relaxed);
        let enrolled = self.is_enrolled(&worktree.path);
        if enrolled || !worktree.path.try_exists().map_err(failed)? {
            if discard {
                self.discard(project, worktree)?;
            } else {
                self.save_work(project, worktree)?;
                saved.store(true, Ordering::Relaxed);
                self.remove_landed(project, worktree)?;
            }
            return Ok(None);
        }
        self.refuse_in_fork(worktree)?;
        // The tip is read before the save: a branch that moves after it fails the delete below.
        let tip = self.made_tip(project, worktree)?;
        if !discard {
            self.save_work(project, worktree)?;
        }
        saved.store(true, Ordering::Relaxed);
        // AF8717j: whatever branch the folder is on, or none, or a folder git lost.
        let (entry, made) = self.listing(project, worktree)?;
        let aside = set_aside(&worktree.path)?;
        let tip = self.deletable_tip(project, made.as_deref(), tip)?;
        let dropped = self.drop_worktree(project, &worktree.path, entry.as_ref());
        let drop_failed = dropped.is_err();
        let pruned =
            dropped.and_then(|()| self.delete_made(project, made.as_deref(), tip.as_deref()));
        if let Err(err) = pruned {
            if let (true, Some(entry), Some(_)) = (drop_failed, &entry, &aside)
                && self
                    .listed(project)
                    .is_ok_and(|listed| listed.iter().all(|other| other.path != entry.path))
            {
                let _ = self.delete_made(project, made.as_deref(), tip.as_deref());
                return Ok(aside);
            }
            if let Some(aside) = &aside {
                let _ = rename_directory(aside, &worktree.path);
            }
            // AF8717m: failed is decided by the folder, never by the step's exit code alone.
            let gone = !worktree.path.try_exists().unwrap_or(true)
                && aside
                    .as_ref()
                    .is_none_or(|aside| !aside.try_exists().unwrap_or(true));
            if !gone {
                return Err(err);
            }
            // The leftover registration and branch go now; the saved ref holds the work.
            let _ = self.run(project, &["worktree", "prune"]);
            let _ = self.delete_made(project, made.as_deref(), tip.as_deref());
            return Ok(None);
        }
        Ok(aside)
    }

    pub fn remove_landed(&self, project: &Path, worktree: &Worktree) -> Result<(), RpcError> {
        if self.never_removes(worktree) {
            return Ok(());
        }
        let expected = self.made_tip(project, worktree)?;
        self.remove_at_tip(project, worktree, expected.as_deref())
    }

    /// AF8717j: save, then take the folder off git's list and delete it, whatever branch it is
    /// on, and delete the branch roundup made at `expected`.
    fn remove_at_tip(
        &self,
        project: &Path,
        worktree: &Worktree,
        expected: Option<&str>,
    ) -> Result<(), RpcError> {
        self.save_work(project, worktree)?;
        if self.made_tip(project, worktree)?.as_deref() != expected {
            return Err(failed("Worktree branch changed during removal"));
        }
        if self.is_enrolled(&worktree.path) {
            return self.release_prepared(project, worktree, expected);
        }
        // A folder already gone loses only git's record of it.
        let (entry, made) = self.listing(project, worktree)?;
        let expected = self.deletable_tip(project, made.as_deref(), expected.map(str::to_owned))?;
        self.drop_worktree(project, &worktree.path, entry.as_ref())?;
        self.delete_made(project, made.as_deref(), expected.as_deref())
    }
}

/// RM9142c: how long the `git` commands of work nobody waits on may take together.
const UNWATCHED_BOUND: std::time::Duration = std::time::Duration::from_secs(120);

impl Git {
    /// RM9142c: the budget of work that runs after its reply, which no one waits on: long enough
    /// for a loaded machine to save many large folders at once, short enough that a hung `git`
    /// still ends.
    pub(crate) fn unwatched(&self) -> Self {
        Self {
            deadline: Some(std::time::Instant::now() + UNWATCHED_BOUND.max(self.bound)),
            ..self.clone()
        }
    }
}

/// AF8717j: the git steps that drop a folder roundup made, whatever it holds.
impl Git {
    /// AF8717j: unlock the folder git lists at `path` (a lock never keeps roundup's own folder).
    pub(super) fn unlock(&self, project: &Path, path: &Path) -> Result<(), RpcError> {
        if self
            .listed_at(project, path)?
            .is_some_and(|entry| entry.locked.is_some())
        {
            self.unlock_listed(project, path)?;
        }
        Ok(())
    }

    fn unlock_listed(&self, project: &Path, path: &Path) -> Result<(), RpcError> {
        // As git lists it: a gone folder's symlinked parent no longer resolves.
        let listed = self.listed_path(path);
        self.run(project, &["worktree", "unlock", &listed.to_string_lossy()])
            .map(drop)
            .map_err(failed)
    }

    /// AF8717j: what git lists for a folder roundup is about to drop: its entry, and the branch
    /// roundup made for it unless another folder has that branch checked out. Read before any
    /// write, so no read waits for the writers' turn and its deadline.
    pub(super) fn listing(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<(Option<Listed>, Option<String>), RpcError> {
        let path = self.listed_path(&worktree.path);
        let made = match self.made_branch(project, worktree)? {
            Some(made) => Some(made),
            None => self.unrecorded_branch(project, worktree)?,
        };
        let listed = self.listed(project)?;
        let made = made.filter(|made| {
            let short = made.trim_start_matches("refs/heads/");
            !listed
                .iter()
                .any(|entry| entry.path != path && entry.branch.as_deref() == Some(short))
        });
        Ok((listed.into_iter().find(|entry| entry.path == path), made))
    }

    /// AF8717l: the branch of an Agent spawned before the record existed: `roundup/agent-<id>`,
    /// once the work is saved, when its tip is the tip the save holds or lies on the Base. Never
    /// recorded, so no other branch is ever taken for roundup's.
    fn unrecorded_branch(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<Option<String>, RpcError> {
        let id = worktree.agent_key();
        let name = format!("refs/heads/roundup/agent-{id}");
        if worktree.branch != format!("roundup/agent-{id}") {
            return Ok(None);
        }
        let Some(tip) = self.reference(project, &name)? else {
            return Ok(None);
        };
        let on_base = self
            .run(
                project,
                &["merge-base", "--is-ancestor", &tip, &worktree.base],
            )
            .is_ok();
        let pinned = match self.reference(project, &saved_ref(&id))? {
            Some(saved) => {
                let subject = self
                    .run(project, &["log", "-1", "--format=%s", &saved])
                    .map_err(failed)?;
                let head = if subject == "roundup saved work" || subject == "roundup saved commits"
                {
                    self.run(project, &["rev-parse", &format!("{saved}^")])
                        .map_err(failed)
                        .map(Some)?
                } else {
                    Some(saved)
                };
                head.as_deref() == Some(tip.as_str())
            }
            None => false,
        };
        Ok((on_base || pinned).then_some(name))
    }

    /// The tip `delete_made` deletes at: the recorded one, else an unrecorded branch's tip now.
    fn deletable_tip(
        &self,
        project: &Path,
        made: Option<&str>,
        tip: Option<String>,
    ) -> Result<Option<String>, RpcError> {
        match (tip, made) {
            (None, Some(made)) => self.reference(project, made),
            (tip, _) => Ok(tip),
        }
    }

    /// Take the folder at `path` off git's list, lock and all, deleting what is left of it; a
    /// folder git does not list is deleted. `entry` is what git listed there. RM9142d: a folder
    /// on this Mac is renamed aside first and deleted by `delete_aside_later`, so no Git budget
    /// waits for its size.
    pub(super) fn drop_worktree(
        &self,
        project: &Path,
        path: &Path,
        entry: Option<&Listed>,
    ) -> Result<(), RpcError> {
        let local = matches!(self.remote(), Ok(None));
        match entry {
            Some(entry) => {
                if entry.locked.is_some() {
                    self.unlock_listed(project, path)?;
                }
                // As git lists it, read before the folder moves: a symlinked parent still resolves.
                let listed = self.listed_path(path);
                let aside = if local && path.try_exists().map_err(failed)? {
                    set_aside(path)?
                } else {
                    None
                };
                let removed = self.run(
                    project,
                    &["worktree", "remove", "--force", &listed.to_string_lossy()],
                );
                match (removed, aside) {
                    (Ok(_), Some(aside)) => delete_aside_later(aside),
                    (Ok(_), None) => {}
                    (Err(err), aside) => {
                        if let Some(aside) = aside {
                            rename_directory(&aside, path).map_err(failed)?;
                        }
                        return Err(failed(err));
                    }
                }
            }
            None if local && path.try_exists().map_err(failed)? => {
                if let Some(aside) = set_aside(path)? {
                    delete_aside_later(aside);
                }
            }
            None if self.exists(path) => std::fs::remove_dir_all(path).map_err(failed)?,
            None => {}
        }
        Ok(())
    }

    /// AF8717j: delete `branch`, the branch roundup made, at `tip`. The record of its name stays
    /// so an undo makes it again.
    pub(super) fn delete_made(
        &self,
        project: &Path,
        branch: Option<&str>,
        tip: Option<&str>,
    ) -> Result<(), RpcError> {
        if let (Some(branch), Some(tip)) = (branch, tip) {
            self.delete_branch(project, branch, tip)?;
        }
        Ok(())
    }

    /// AF8717n: delete the branch `reference` (`refs/heads/…`) only while it is at `tip`, then drop
    /// its section from the git config. A section that stays is logged and fails nothing.
    pub(super) fn delete_branch(
        &self,
        project: &Path,
        reference: &str,
        tip: &str,
    ) -> Result<(), RpcError> {
        self.run(project, &["update-ref", "-d", reference, tip])
            .map_err(failed)?;
        let section = format!("branch.{}", reference.trim_start_matches("refs/heads/"));
        match self.run(project, &["config", "--remove-section", &section]) {
            Err(err) if !err.contains("no such section") => {
                log::warn!("agents: could not drop the git config section {section}: {err}");
            }
            _ => {}
        }
        Ok(())
    }

    /// AF8717j: record that roundup made `branch` for the folder, under whatever name; only a
    /// branch so recorded is ever deleted. A symbolic ref outside `refs/heads/` holds the name.
    pub(super) fn record_made(
        &self,
        project: &Path,
        worktree: &Worktree,
        branch: &str,
    ) -> Result<(), RpcError> {
        self.run(project, &["symbolic-ref", &made_record(worktree), branch])
            .map(drop)
            .map_err(failed)
    }

    /// Drop the record `record_made` wrote, never the branch it names.
    pub(super) fn forget_made(&self, project: &Path, worktree: &Worktree) -> Result<(), RpcError> {
        self.run(
            project,
            &["update-ref", "--no-deref", "-d", &made_record(worktree)],
        )
        .map(drop)
        .map_err(failed)
    }

    /// The full name of the branch roundup made for the folder; `None` when nothing records one.
    pub(super) fn made_branch(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<Option<String>, RpcError> {
        let output = self
            .output(
                project,
                &["symbolic-ref", "-q", &made_record(worktree)],
                None,
            )
            .map_err(failed)?;
        match output.status.code() {
            Some(0) => Ok(Some(
                String::from_utf8_lossy(&output.stdout).trim().to_owned(),
            )),
            Some(1) => Ok(None),
            _ => Err(failed(String::from_utf8_lossy(&output.stderr).trim())),
        }
    }

    /// The commit the branch roundup made for the folder is at, if it is recorded and exists.
    pub(super) fn made_tip(
        &self,
        project: &Path,
        worktree: &Worktree,
    ) -> Result<Option<String>, RpcError> {
        match self.made_branch(project, worktree)? {
            Some(branch) => self.reference(project, &branch),
            None => Ok(None),
        }
    }
}

pub(super) fn made_record(worktree: &Worktree) -> String {
    format!("refs/roundup/made/{}", worktree.agent_key())
}

static ASIDE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

/// The name every set-aside directory starts with, beside the folder it was.
pub(super) const ASIDE_PREFIX: &str = ".roundup-removing-";

/// IA8643e, RM9142d: rename the folder at `path` to a hidden sibling on the same volume, one
/// rename whatever its size, and return the sibling's path.
pub(super) fn set_aside(path: &Path) -> Result<Option<PathBuf>, RpcError> {
    let aside = path
        .parent()
        .ok_or_else(|| failed("Worktree has no parent"))?
        .join(format!(
            "{ASIDE_PREFIX}{}-{}",
            std::process::id(),
            ASIDE.fetch_add(1, std::sync::atomic::Ordering::Relaxed)
        ));
    // RN9318a: a folder gone before the rename is what the removal wants.
    match rename_directory(path, &aside) {
        Ok(()) => Ok(Some(aside)),
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(err) => Err(failed(err)),
    }
}

type Delete = (PathBuf, Option<Sender<std::io::Result<()>>>);

/// RM9142e: one delete at a time. Four at once took 1.3 to 2 times the CPU of four in turn.
static DELETES: LazyLock<Sender<Delete>> = LazyLock::new(|| {
    let (queue, deletes) = channel::<Delete>();
    let spawned = std::thread::Builder::new()
        .name("worktree-delete".into())
        .spawn(move || {
            #[cfg(target_vendor = "apple")]
            if let Err(err) = native::run_in_background() {
                log::warn!("agents: folder deletes run at normal priority: {err}");
            }
            for (aside, waiting) in deletes {
                let deleted = std::fs::remove_dir_all(&aside);
                match (waiting, deleted) {
                    (Some(caller), deleted) => drop(caller.send(deleted)),
                    (None, Err(err)) => {
                        log::warn!("agents: could not delete {}: {err}", aside.display());
                    }
                    (None, Ok(())) => {}
                }
            }
        });
    if let Err(err) = spawned {
        log::warn!("agents: could not start the folder deletes: {err}");
    }
    queue
});

/// Delete a set-aside directory and wait; a failure leaves a hidden sibling, never a Worktree.
pub fn delete_aside(aside: &Path) -> std::io::Result<()> {
    let (caller, outcome) = channel();
    DELETES
        .send((aside.to_owned(), Some(caller)))
        .map_err(std::io::Error::other)?;
    outcome.recv().map_err(std::io::Error::other)?
}

/// RM9142d: a directory that cannot be deleted waits for `delete_leftovers` at the next start.
pub fn delete_aside_later(aside: PathBuf) {
    if let Err(err) = DELETES.send((aside, None)) {
        log::warn!("agents: could not queue a folder delete: {err}");
    }
}

/// RM9142d: delete each directory an earlier Daemon set aside in `parent` and did not finish
/// deleting; this process's own are its queue's. Returns the failures, one line each.
fn delete_set_aside(parent: &Path) -> Vec<String> {
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Vec::new();
    };
    let own = format!("{ASIDE_PREFIX}{}-", std::process::id());
    entries
        .flatten()
        .filter(|entry| {
            let name = entry.file_name();
            let name = name.to_string_lossy();
            name.starts_with(ASIDE_PREFIX) && !name.starts_with(&own)
        })
        .filter_map(|entry| {
            delete_aside(&entry.path())
                .err()
                .map(|err| format!("{}: {err}", entry.path().display()))
        })
        .collect()
}

impl Git {
    /// RM9142d: delete what removals set aside beside the Project's Agent folders on this Mac
    /// and did not finish deleting. A Fork leaves them to the live App. Returns the failures.
    pub(crate) fn delete_leftovers(&self, project: &Path) -> Vec<String> {
        if self.is_forked() || !matches!(self.remote(), Ok(None)) {
            return Vec::new();
        }
        [
            self.worktree_parent(project),
            Some(project.join(".roundup").join("worktrees")),
        ]
        .into_iter()
        .flatten()
        .flat_map(|parent| delete_set_aside(&parent))
        .collect()
    }
}

pub(crate) struct Removal {
    git: Git,
    project: PathBuf,
    entries: Vec<(Worktree, Option<String>, Option<tempfile::TempDir>)>,
    removed: bool,
}

impl Removal {
    pub(crate) fn remove(&mut self, git: &Git, project: &Path) -> Result<(), RpcError> {
        for (worktree, tip, _) in &self.entries {
            let (git, project) = git.at(worktree.location.as_ref(), project);
            git.remove_at_tip(&project, worktree, tip.as_deref())?;
        }
        // The caller explicitly restores on storage failure. Otherwise Drop cleans backups
        // only after the coordinated commit has returned successfully.
        self.removed = true;
        Ok(())
    }

    pub(crate) fn restore(mut self, git: &Git, project: &Path) -> Result<(), RpcError> {
        self.restore_all(git, project)
    }

    fn restore_all(&mut self, git: &Git, project: &Path) -> Result<(), RpcError> {
        // Preparation can exhaust its budget after moving earlier Worktrees. Rollback
        // needs its own bounded budget to restore them instead of retaining every backup.
        let git = if git.deadline.is_some() {
            git.bounded()
        } else {
            git.clone()
        };
        self.removed = true;
        let mut errors = Vec::new();
        for (worktree, tip, backup) in self.entries.iter_mut().rev() {
            let (git, repo) = git.at(worktree.location.as_ref(), project);
            let project = repo.as_path();
            let mut moved_back = false;
            let result = (|| {
                // The record outlives the branch's deletion, so the branch's name is still known.
                if let (Some(tip), Some(reference)) =
                    (tip.as_ref(), git.made_branch(project, worktree)?)
                {
                    // A surviving ref may belong to an external writer; only recreate absent refs.
                    if git.reference(project, &reference)?.is_none() {
                        git.run(project, &["update-ref", &reference, tip, ""])
                            .map_err(failed)?;
                    }
                }
                let Some(backup) = backup.as_ref() else {
                    if let Some(tip) = tip
                        && git.is_enrolled(&worktree.path)
                    {
                        git.reattach_prepared(worktree, tip)?;
                    }
                    return Ok(());
                };
                let saved = backup.path().join("worktree");
                if !saved.try_exists().map_err(failed)? {
                    return Ok(());
                }
                if std::fs::symlink_metadata(&worktree.path).is_ok() {
                    return Err(failed("original Worktree path contains external files"));
                }
                let registered = git
                    .registered_worktrees(project)?
                    .iter()
                    .any(|(path, _)| *path == canonical_path(&worktree.path));
                if registered {
                    retain_directory(&saved, &worktree.path, rename_directory)?;
                    moved_back = true;
                } else {
                    // Rebuild git's administrative files away from the original path. No git
                    // command runs inside the retained directory, and Base never changes.
                    let staging = tempfile::tempdir().map_err(failed)?;
                    let checkout = staging.path().join("restore");
                    git.run(
                        project,
                        &[
                            "worktree",
                            "add",
                            "--force",
                            &checkout.to_string_lossy(),
                            &worktree.branch,
                        ],
                    )
                    .map_err(failed)?;
                    let registration = std::fs::read(checkout.join(".git")).map_err(failed)?;
                    // Replace the retained pointer before exposing the restored path. Removing
                    // a symlink here never writes through it to an external registration file.
                    let pointer = saved.join(".git");
                    std::fs::remove_file(&pointer).map_err(failed)?;
                    std::fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(pointer)
                        .map_err(failed)?
                        .write_all(&registration)
                        .map_err(failed)?;
                    retain_directory(&saved, &worktree.path, rename_directory)?;
                    moved_back = true;
                    git.run(
                        project,
                        &["worktree", "repair", &worktree.path.to_string_lossy()],
                    )
                    .map_err(failed)?;
                }
                Ok(())
            })();
            if let Err(err) = result {
                if moved_back && let Some(kept) = backup.as_ref() {
                    // A git-registration repair can fail after the files moved back. Retain
                    // those files again so the reported backup remains directly recoverable.
                    let saved = kept.path().join("worktree");
                    if let Err(retain) = retain_directory(&worktree.path, &saved, rename_directory)
                    {
                        errors.push(format!(
                            "{retain}; Worktree files remain at {}",
                            worktree.path.display()
                        ));
                    }
                }
                if let Some(backup) = backup.take() {
                    let path = backup.keep();
                    errors.push(format!("{err}; Worktree backup kept at {}", path.display()));
                } else {
                    errors.push(err.to_string());
                }
            }
        }
        if errors.is_empty() {
            Ok(())
        } else {
            Err(failed(errors.join("; ")))
        }
    }
}

impl Drop for Removal {
    fn drop(&mut self) {
        if !self.removed {
            // Judgement can fail before remove is called. Restore those prepared moves too;
            // restore_all keeps and reports every backup it cannot safely restore.
            let git = self.git.clone();
            let project = self.project.clone();
            if let Err(err) = self.restore_all(&git, &project) {
                log::warn!("{err}");
            }
        }
    }
}

fn validate_directory(path: &Path) -> Result<(), RpcError> {
    use fs_more::directory::{DirectoryScanOptions, DirectoryScanner};
    for entry in DirectoryScanner::new(path, DirectoryScanOptions::default()) {
        let entry = entry.map_err(failed)?;
        let kind = entry.metadata().file_type();
        if !(kind.is_file() || kind.is_dir() || kind.is_symlink()) {
            return Err(failed(format!(
                "cannot retain special Worktree file {}",
                entry.path().display()
            )));
        }
    }
    Ok(())
}

fn rename_directory(from: &Path, to: &Path) -> std::io::Result<()> {
    // NOREPLACE closes the check/rename race with external writers, even an empty directory.
    rustix::fs::renameat_with(
        rustix::fs::CWD,
        from,
        rustix::fs::CWD,
        to,
        rustix::fs::RenameFlags::NOREPLACE,
    )
    .map_err(Into::into)
}

fn retain_directory(
    from: &Path,
    to: &Path,
    rename: impl FnOnce(&Path, &Path) -> std::io::Result<()>,
) -> Result<(), RpcError> {
    match rename(from, to) {
        Ok(()) => Ok(()),
        Err(err) if err.kind() == std::io::ErrorKind::CrossesDevices => {
            use fs_more::directory::{
                DestinationDirectoryRule, DirectoryCopyOptions, DirectoryScanOptions,
                DirectoryScanner,
            };
            validate_directory(from)?;
            fs_more::directory::copy_directory(
                from,
                to,
                DirectoryCopyOptions {
                    destination_directory_rule: DestinationDirectoryRule::DisallowExisting,
                    ..DirectoryCopyOptions::default()
                },
            )
            .map_err(failed)?;
            // fs-more preserves regular-file modes and links, but creates directories with
            // default modes. Set directory modes after copying their contents, deepest first.
            let directories = DirectoryScanner::new(from, DirectoryScanOptions::default())
                .into_iter()
                .collect::<Result<Vec<_>, _>>()
                .map_err(failed)?;
            for entry in directories.iter().rev().filter(|e| e.metadata().is_dir()) {
                let relative = entry.path().strip_prefix(from).map_err(failed)?;
                std::fs::set_permissions(to.join(relative), entry.metadata().permissions())
                    .map_err(failed)?;
            }
            std::fs::remove_dir_all(from).map_err(failed)
        }
        Err(err) => Err(failed(err)),
    }
}
