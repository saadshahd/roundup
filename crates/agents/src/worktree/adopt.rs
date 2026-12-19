//! G10/G11: the user's own git worktrees an Agent may start in. Reads only: nothing here writes a
//! ref, a file or git's worktree list.

use std::path::{Path, PathBuf};

use contracts::agent::Adoptable;
use rpc::RpcError;

use super::{
    Git, Listed, MISSING_REFUSAL, Worktree, WorktreeError, canonical_path, failed, invalid,
};

/// A directory (or git's own state in it) that means a merge, rebase, cherry-pick, revert or bisect
/// is running.
const OPERATION_STATE: [&str; 7] = [
    "MERGE_HEAD",
    "rebase-merge",
    "rebase-apply",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "BISECT_LOG",
    "index.lock",
];

impl Git {
    /// G10: a row for each listed worktree but the primary checkout. `busy` holds the directories
    /// an Agent or Terminal of this Rail works in; `recorded` those any Agent's node records.
    pub fn adoptable(
        &self,
        project: &Path,
        busy: &[PathBuf],
        recorded: &[PathBuf],
    ) -> Result<Vec<Adoptable>, RpcError> {
        let base = self.adoption_base(project)?;
        self.listed(project)?
            .into_iter()
            .skip(1)
            .map(|entry| {
                let refusal = self.refusal(&entry, busy, recorded);
                let (ahead, dirty, changed) = match (&entry.branch, self.exists(&entry.path)) {
                    (Some(branch), true) => (
                        self.ahead_of(project, &base, branch).unwrap_or(0),
                        self.dirty_at(&entry.path).unwrap_or(false),
                        self.changed_against(&entry.path, &base),
                    ),
                    _ => (0, false, 0),
                };
                Ok(Adoptable {
                    path: entry.path.to_string_lossy().into_owned(),
                    branch: entry.branch,
                    ahead,
                    dirty,
                    changed,
                    refusal: refusal.map(str::to_owned),
                })
            })
            .collect()
    }

    /// G10: the Worktree `agent.adopt {path, branch}` starts an Agent in, or the refusal. Changes
    /// nothing. The Base is the Project's now, recorded once (G11).
    pub fn adopt_check(
        &self,
        project: &Path,
        path: &Path,
        branch: &str,
        busy: &[PathBuf],
        recorded: &[PathBuf],
    ) -> Result<Worktree, RpcError> {
        let listed = self.listed(project)?;
        let path = self.listed_path(path);
        let Some(position) = listed.iter().position(|entry| entry.path == path) else {
            return Err(if self.in_other_repository(project, &path) {
                invalid("other_repository", path.display())
            } else {
                invalid("not_registered", path.display())
            });
        };
        if position == 0 {
            return Err(invalid("primary_checkout", path.display()));
        }
        let Some(entry) = listed.get(position) else {
            return Err(invalid("not_registered", path.display()));
        };
        if let Some(refusal) = self.refusal(entry, busy, recorded) {
            return Err(refusal_error(refusal, &path));
        }
        if entry.branch.as_deref() != Some(branch) {
            return Err(RpcError::conflict(format!(
                "adopt_stale: {} is not on {branch} now",
                path.display()
            )));
        }
        let base = self.adoption_base(project)?;
        Ok(Worktree {
            path,
            branch: branch.to_owned(),
            base,
            adopted: true,
            location: None,
            agent: None,
        })
    }

    pub fn unowned_worktree(
        &self,
        project: &Path,
        branch: &str,
        owned: &[PathBuf],
    ) -> Result<Option<Worktree>, RpcError> {
        let Some(entry) = self
            .listed(project)?
            .into_iter()
            .skip(1)
            .find(|entry| entry.branch.as_deref() == Some(branch))
        else {
            return Ok(None);
        };
        if !self.exists(&entry.path)
            || self.operation_in_progress(&entry.path)
            || owned.iter().any(|path| canonical_path(path) == entry.path)
        {
            return Ok(None);
        }
        Ok(Some(Worktree {
            base: self.adoption_base(project)?,
            path: entry.path,
            branch: branch.to_owned(),
            adopted: true,
            location: None,
            agent: None,
        }))
    }

    pub(crate) fn unpushed(&self, worktree: &Worktree) -> Result<Vec<(String, String)>, RpcError> {
        let branch = format!("refs/heads/{}", worktree.branch);
        let base = format!("refs/heads/{}", worktree.base);
        let mut args = vec!["log", "--format=%h %s", &branch, "--not", "--remotes"];
        if self.reference(&worktree.path, &base)?.is_some() {
            args.push(&base);
        }
        Ok(self
            .run(&worktree.path, &args)
            .map_err(failed)?
            .lines()
            .filter_map(|line| line.split_once(' '))
            .map(|(id, subject)| (id.to_owned(), subject.to_owned()))
            .collect())
    }

    fn adoption_base(&self, project: &Path) -> Result<String, RpcError> {
        self.run(project, &["symbolic-ref", "--short", "HEAD"])
            .map_err(|err| {
                if self.check_deadline().is_err() {
                    failed(err)
                } else {
                    invalid("no_base", "HEAD is detached")
                }
            })
    }

    fn refusal(
        &self,
        entry: &Listed,
        busy: &[PathBuf],
        recorded: &[PathBuf],
    ) -> Option<&'static str> {
        let owned = entry
            .branch
            .as_deref()
            .is_some_and(|branch| branch.starts_with("roundup/agent-"))
            || recorded
                .iter()
                .any(|path| canonical_path(path) == entry.path);
        if owned {
            return Some("owned_branch");
        }
        if entry.branch.is_none() {
            return Some("detached_head");
        }
        if !self.exists(&entry.path) {
            return Some(MISSING_REFUSAL);
        }
        if self.operation_in_progress(&entry.path) {
            return Some("operation_in_progress");
        }
        if self.is_enrolled(&entry.path)
            || busy.iter().any(|path| canonical_path(path) == entry.path)
        {
            return Some("worktree_in_use");
        }
        None
    }

    fn operation_in_progress(&self, dir: &Path) -> bool {
        OPERATION_STATE.iter().any(|name| {
            self.run(dir, &["rev-parse", "--git-path", name])
                .is_ok_and(|found| {
                    let found = Path::new(found.trim());
                    let found = if found.is_absolute() {
                        found.to_owned()
                    } else {
                        dir.join(found)
                    };
                    self.exists(&found)
                })
        })
    }

    fn in_other_repository(&self, project: &Path, path: &Path) -> bool {
        let common = |dir: &Path| {
            self.run(
                dir,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .ok()
            .map(|dir| canonical_path(Path::new(dir.trim())))
        };
        self.exists(path)
            && match (common(path), common(project)) {
                (Some(theirs), Some(ours)) => theirs != ours,
                (Some(_), None) => true,
                _ => false,
            }
    }

    /// G15: the files `git diff --stat` reports against the Base, untracked ones not counted.
    fn changed_against(&self, dir: &Path, base: &str) -> u32 {
        self.run(dir, &["diff", "--numstat", base, "--"])
            .map(|stat| stat.lines().count().try_into().unwrap_or(u32::MAX))
            .unwrap_or(0)
    }

    fn ahead_of(&self, project: &Path, base: &str, branch: &str) -> Option<u32> {
        let range = format!("{base}..refs/heads/{branch}");
        self.run(project, &["rev-list", "--count", &range])
            .ok()?
            .trim()
            .parse()
            .ok()
    }

    fn dirty_at(&self, dir: &Path) -> Result<bool, RpcError> {
        self.dirty(&Worktree {
            path: dir.to_owned(),
            branch: String::new(),
            base: String::new(),
            adopted: true,
            location: None,
            agent: None,
        })
    }
}

fn refusal_error(refusal: &str, path: &Path) -> RpcError {
    match refusal {
        MISSING_REFUSAL => WorktreeError::Missing(path.display().to_string()).into(),
        "worktree_in_use" => RpcError::conflict(format!("worktree_in_use: {}", path.display())),
        name => invalid(name, path.display()),
    }
}
