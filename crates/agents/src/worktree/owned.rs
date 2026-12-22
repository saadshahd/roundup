//! U7186a: what an Agent's recorded file writes leave changed, per repository and branch.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use contracts::agent::{CompareTarget, FileComparison, OwnedGroup, OwnedGroupKey};
use rpc::RpcError;

use super::{Git, Worktree, failed, invalid};

/// A repository's main checkout and the checkout of one of its git worktrees (`top`), keyed to the
/// files of `top` the Agent wrote, relative to it.
type Sites = BTreeMap<(PathBuf, PathBuf), BTreeSet<PathBuf>>;

/// U8041a: the commit HEAD stood at before the Agent's first write, per checkout top.
pub type Starts = Vec<(PathBuf, String)>;

impl Git {
    /// One group per repository and branch the absolute `edits` sit in, sorted by repo then branch.
    /// Each group lists only the edited files that now differ from the merge base with the remote's
    /// main (U7672b). A missing repository or an unreadable one is omitted. Runs no command that writes.
    pub fn owned_groups(&self, project: &Path, edits: &[String]) -> Vec<OwnedGroup> {
        self.owned_groups_since(project, edits, &[])
    }

    /// U8041a: `owned_groups`, where a group on the default branch lists from the start commit
    /// `starts` records for its checkout, else the one the branch's reflog recorded at the first write.
    /// CWL1a, CWL1b: only repositories whose main checkout is `project` or below it, and no file the
    /// Base's upstream holds (LR8672b) nor a group left with no file.
    pub fn owned_groups_since(
        &self,
        project: &Path,
        edits: &[String],
        starts: &[(PathBuf, String)],
    ) -> Vec<OwnedGroup> {
        let project = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        let mut groups: Vec<OwnedGroup> = Vec::new();
        for ((repo, top), written) in self.sites(edits) {
            if !repo.starts_with(&project) {
                continue;
            }
            if let Some(group) = self.owned_group(&repo, &top, &written, starts) {
                let at = groups.partition_point(|each| {
                    (&each.repo, &each.branch) <= (&group.repo, &group.branch)
                });
                groups.insert(at, group);
            }
        }
        groups
    }

    /// U8041a: the checkout `edit` sits in and the commit its HEAD stands at; none outside a
    /// repository or before the first commit.
    pub fn start_of(&self, edit: &str) -> Option<(PathBuf, String)> {
        let (top, _) = self.locate(Path::new(edit), &mut HashMap::new())?;
        let head = self.commit_at(&top, "HEAD")?;
        Some((top, head))
    }

    /// The canonical checkout roots the absolute `edits` sit in.
    pub fn written_tops(&self, edits: &[String]) -> Vec<PathBuf> {
        self.sites(edits).into_keys().map(|(_, top)| top).collect()
    }

    /// U7853a: `path` as `agent.compareFile` reads it for an Agent with no Worktree: in the checkout
    /// of the group `group` names, as Changes lists it, so `to` is never `Branch`. A group the
    /// `edits` do not sit in is refused whatever the caller names; no path of the caller is opened.
    pub fn compare_group_file(
        &self,
        edits: &[String],
        group: &OwnedGroupKey,
        path: &str,
        to: CompareTarget,
        starts: &[(PathBuf, String)],
    ) -> Result<FileComparison, RpcError> {
        let ((_, top), written) = self.group_site(edits, group, to)?;
        let (base, _) = self.group_base(&top, &group.branch, &written, starts)?;
        self.compare_file_from(&top, path, to, Some(&base))
    }

    /// U7955a: the checkout of the group `group` names, as a Worktree the reads that take one run
    /// on: its HEAD's branch, and the base `agent.ownedChanges` lists from (U8119a).
    /// Refused as `compare_group_file` refuses; no path of the caller is opened.
    pub fn group_worktree(
        &self,
        edits: &[String],
        group: &OwnedGroupKey,
        to: CompareTarget,
        starts: &[(PathBuf, String)],
    ) -> Result<Worktree, RpcError> {
        let ((_, path), written) = self.group_site(edits, group, to)?;
        let (base, _) = self.group_base(&path, &group.branch, &written, starts)?;
        Ok(Worktree {
            path,
            branch: group.branch.clone(),
            base,
            adopted: true,
            location: None,
            agent: None,
        })
    }

    /// The checkout and written files the `edits` hold for `group`: a group is read as Changes,
    /// not Branch.
    fn group_site(
        &self,
        edits: &[String],
        group: &OwnedGroupKey,
        to: CompareTarget,
    ) -> Result<((PathBuf, PathBuf), BTreeSet<PathBuf>), RpcError> {
        if to == CompareTarget::Branch {
            return Err(invalid(
                "group_target",
                "a group is read as Changes, not Branch",
            ));
        }
        self.sites(edits)
            .into_iter()
            .find(|((repo, top), _)| {
                repo == Path::new(&group.repo)
                    && self
                        .branch_of(top)
                        .is_some_and(|branch| branch == group.branch)
            })
            .ok_or_else(|| {
                invalid(
                    "unsafe_path",
                    "not a repository and branch the Agent wrote in",
                )
            })
    }

    /// U8041a, U8041b: the commit a group on `branch` lists from, and its name. On the default
    /// branch it is where the Agent started; otherwise the merge base with the default branch.
    fn group_base(
        &self,
        top: &Path,
        branch: &str,
        written: &BTreeSet<PathBuf>,
        starts: &[(PathBuf, String)],
    ) -> Result<(String, &'static str), RpcError> {
        let (default, reference) = self
            .default_branch(top)
            .ok_or_else(|| failed("no default branch"))?;
        if branch == default
            && let Some(start) = starts
                .iter()
                .find(|(each, _)| each == top)
                .map(|(_, start)| start.clone())
                .or_else(|| self.reflog_start(top, branch, written))
        {
            return Ok((start, "since the Agent started"));
        }
        if let Some(start) = self.shared_start(top, starts) {
            return Ok((start, "since the Agent started"));
        }
        let base = self
            .run(top, &["merge-base", &reference, "HEAD"])
            .map_err(failed)?;
        let name = if reference.starts_with("origin/") {
            "the remote's main"
        } else {
            "the local main"
        };
        Ok((base, name))
    }

    /// U9463a: the start commit recorded for `top` when it is a repository's main checkout, where
    /// no Worktree keeps the Agent's branch apart, so its committed writes still list.
    fn shared_start(&self, top: &Path, starts: &[(PathBuf, String)]) -> Option<String> {
        let start = starts.iter().find(|(each, _)| each == top)?.1.clone();
        (self.common_root(top).as_deref() == Some(top)).then_some(start)
    }

    /// U8041a: for an Agent that started before starts were recorded, the commit `branch` stood at
    /// when the oldest written file was last modified; the first write itself left no time.
    fn reflog_start(
        &self,
        top: &Path,
        branch: &str,
        written: &BTreeSet<PathBuf>,
    ) -> Option<String> {
        let first = written
            .iter()
            .filter_map(|rel| std::fs::metadata(top.join(rel)).ok()?.modified().ok())
            .min()?
            .duration_since(std::time::UNIX_EPOCH)
            .ok()?
            .as_secs();
        self.commit_at(top, &format!("refs/heads/{branch}@{{{first}}}"))
    }

    fn branch_of(&self, top: &Path) -> Option<String> {
        self.run(top, &["rev-parse", "--abbrev-ref", "HEAD"]).ok()
    }

    pub(super) fn commit_at(&self, top: &Path, rev: &str) -> Option<String> {
        self.run(top, &["rev-parse", "--verify", "--quiet", rev])
            .ok()
    }

    /// LH25: the top of the linked git worktree holding the newest of `edits` (oldest first) whose
    /// checkout still exists; a write in a main checkout or outside a repository is passed over.
    pub fn newest_checkout(&self, edits: &[String]) -> Option<PathBuf> {
        let mut tops = HashMap::new();
        edits.iter().rev().find_map(|edit| {
            let (top, _) = self.locate(Path::new(edit), &mut tops)?;
            let linked = self.common_root(&top).is_some_and(|common| common != top);
            (linked && top.is_dir()).then_some(top)
        })
    }

    /// Where the absolute `edits` sit: per (main checkout, git worktree) the files written there.
    /// Git runs once per folder and per repository, not once per edit.
    fn sites(&self, edits: &[String]) -> Sites {
        let (mut tops, mut commons) = (HashMap::new(), HashMap::<PathBuf, PathBuf>::new());
        let mut sites = Sites::new();
        for edit in edits {
            if let Some((top, rel)) = self.locate(Path::new(edit), &mut tops) {
                let common = commons
                    .entry(top.clone())
                    .or_insert_with(|| self.common_root(&top).unwrap_or_else(|| top.clone()))
                    .clone();
                sites.entry((common, top)).or_default().insert(rel);
            }
        }
        sites
    }

    /// The repository root holding `path` (canonical) and `path` relative to it; `tops` holds the
    /// root already found for each folder.
    fn locate(
        &self,
        path: &Path,
        tops: &mut HashMap<PathBuf, Option<PathBuf>>,
    ) -> Option<(PathBuf, PathBuf)> {
        let name = path.file_name()?;
        let parent = path.ancestors().skip(1).find(|dir| dir.is_dir())?;
        let top = tops
            .entry(parent.to_path_buf())
            .or_insert_with(|| {
                self.run(parent, &["rev-parse", "--show-toplevel"])
                    .ok()
                    .and_then(|top| std::fs::canonicalize(top).ok())
            })
            .clone()?;
        let dir = std::fs::canonicalize(parent).ok()?;
        let rel = if parent == path.parent()? {
            dir.strip_prefix(&top).ok()?.join(name)
        } else {
            dir.strip_prefix(&top)
                .ok()?
                .join(path.strip_prefix(parent).ok()?)
        };
        Some((top, rel))
    }

    /// The main checkout of the repository `top` belongs to, shared by all its git worktrees.
    fn common_root(&self, top: &Path) -> Option<PathBuf> {
        let common = self
            .run(
                top,
                &["rev-parse", "--path-format=absolute", "--git-common-dir"],
            )
            .ok()?;
        let common = std::fs::canonicalize(common).ok()?;
        (common.file_name()? == ".git")
            .then(|| common.parent().map(Path::to_path_buf))
            .flatten()
    }

    /// The repository's default branch: `origin/HEAD`, else `main`, else `master`, local then on `origin`.
    pub(super) fn default_branch(&self, top: &Path) -> Option<(String, String)> {
        if let Ok(full) = self.run(
            top,
            &["symbolic-ref", "--short", "refs/remotes/origin/HEAD"],
        ) && let Some(name) = full.strip_prefix("origin/")
            && self.commit_at(top, &full).is_some()
        {
            return Some((name.to_owned(), full));
        }
        ["main", "master"]
            .iter()
            .find_map(|name| {
                self.commit_at(top, &format!("refs/heads/{name}"))
                    .map(|_| ((*name).to_owned(), (*name).to_owned()))
            })
            .or_else(|| {
                ["main", "master"].iter().find_map(|name| {
                    let full = format!("origin/{name}");
                    self.commit_at(top, &format!("refs/remotes/{full}"))
                        .map(|_| ((*name).to_owned(), full))
                })
            })
    }

    fn owned_group(
        &self,
        repo: &Path,
        top: &Path,
        written: &BTreeSet<PathBuf>,
        starts: &[(PathBuf, String)],
    ) -> Option<OwnedGroup> {
        let branch = self.branch_of(top)?;
        let (base, name) = self.group_base(top, &branch, written, starts).ok()?;
        let mut files = self.files_against(top, &base, None).ok()?;
        files.retain(|file| !file.landed && written.contains(Path::new(&file.path)));
        if files.is_empty() {
            return None;
        }
        Some(OwnedGroup {
            repo: repo.display().to_string(),
            checkout: top.display().to_string(),
            branch,
            base: name.to_owned(),
            files,
        })
    }
}

#[cfg(test)]
#[path = "owned_tests.rs"]
mod tests;
