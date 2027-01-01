use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};

use contracts::agent::{
    ChangedStatus, CompareTarget, FileComparison, FileContent, OwnedGroup, OwnedGroupKey,
};
use rpc::{RpcError, code};

use super::comparison::{file_content, read_worktree_file};
use super::landed::{checkout_of, main_checkout};
use super::{Git, Worktree, WorktreeError, failed, invalid, is_late};

type Sites = BTreeMap<(PathBuf, PathBuf), BTreeSet<PathBuf>>;

pub type Starts = Vec<(PathBuf, String)>;

impl Git {
    pub fn owned_groups(&self, project: &Path, edits: &[String]) -> Vec<OwnedGroup> {
        self.owned_groups_since(project, edits, &[])
    }

    pub fn owned_groups_since(
        &self,
        project: &Path,
        edits: &[String],
        starts: &[(PathBuf, String)],
    ) -> Vec<OwnedGroup> {
        self.read_owned_groups(project, edits, starts)
            .unwrap_or_default()
    }

    pub fn read_owned_groups(
        &self,
        project: &Path,
        edits: &[String],
        starts: &[(PathBuf, String)],
    ) -> Result<Vec<OwnedGroup>, RpcError> {
        let project = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        let mut groups: Vec<OwnedGroup> = Vec::new();
        for ((repo, top), written) in self.sites(edits) {
            if !repo.starts_with(&project) {
                continue;
            }
            if let Some(group) = self.owned_group(&repo, &top, &written, starts)? {
                let at = groups.partition_point(|each| {
                    (&each.repo, &each.branch) <= (&group.repo, &group.branch)
                });
                groups.insert(at, group);
            }
        }
        Ok(groups)
    }

    pub fn start_of(&self, edit: &str) -> Option<(PathBuf, String)> {
        let (top, _) = self.locate(Path::new(edit), &mut HashMap::new())?;
        let head = self.commit_at(&top, "HEAD")?;
        Some((top, head))
    }

    pub fn written_tops(&self, edits: &[String]) -> Vec<PathBuf> {
        self.sites(edits).into_keys().map(|(_, top)| top).collect()
    }

    pub fn compare_group_file(
        &self,
        edits: &[String],
        group: &OwnedGroupKey,
        path: &str,
        to: CompareTarget,
        from: Option<&str>,
    ) -> Result<FileComparison, RpcError> {
        let top = self.group_checkout(edits, group, to)?;
        let old_path = from.unwrap_or(path);
        let old = self.tree_side(&top, &group.base_commit, old_path)?;
        let new = read_worktree_file(&top, path)?;
        let new = self.as_gitlink(&top, path, &old, new);
        let (old, new) = (file_content(old)?, file_content(new)?);
        if old == new_absent() && new == new_absent() {
            return Err(RpcError::new(code::NOT_FOUND, "file_missing"));
        }
        let status = group_status(&old, &new, from.is_some());
        Ok(FileComparison {
            base: group.base_commit.clone(),
            old_path: old_path.to_owned(),
            new_path: path.to_owned(),
            status,
            old,
            new,
        })
    }

    pub fn group_worktree(
        &self,
        edits: &[String],
        group: &OwnedGroupKey,
        to: CompareTarget,
    ) -> Result<Worktree, RpcError> {
        let path = self.group_checkout(edits, group, to)?;
        self.commit_of(&path, &group.base_commit)?;
        Ok(Worktree {
            path,
            branch: group.branch.clone(),
            base: group.base_commit.clone(),
            adopted: true,
            location: None,
            agent: None,
        })
    }

    fn commit_of(&self, top: &Path, commit: &str) -> Result<(), RpcError> {
        self.run(
            top,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{commit}^{{commit}}"),
            ],
        )
        .map(drop)
        .map_err(|err| {
            if is_late(&err) {
                self.slow(err)
            } else {
                invalid("unsafe_path", "the Base is not a commit in the checkout")
            }
        })
    }

    fn group_checkout(
        &self,
        edits: &[String],
        group: &OwnedGroupKey,
        to: CompareTarget,
    ) -> Result<PathBuf, RpcError> {
        if to == CompareTarget::Branch {
            return Err(invalid(
                "group_target",
                "a group is read as Changes, not Branch",
            ));
        }
        let checkout = PathBuf::from(&group.checkout);
        if !checkout.is_dir() {
            return if edits
                .iter()
                .any(|edit| Path::new(edit).starts_with(&checkout))
            {
                Err(WorktreeError::Missing(group.checkout.clone()).into())
            } else {
                Err(refused_site())
            };
        }
        self.sites(edits)
            .into_keys()
            .find(|(repo, top)| repo == Path::new(&group.repo) && *top == checkout)
            .map(|(_, top)| top)
            .ok_or_else(refused_site)
    }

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

    fn shared_start(&self, top: &Path, starts: &[(PathBuf, String)]) -> Option<String> {
        let start = starts.iter().find(|(each, _)| each == top)?.1.clone();
        (main_checkout(top).as_deref() == Some(top)).then_some(start)
    }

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

    fn branch_of(&self, top: &Path) -> Result<String, String> {
        self.run(top, &["rev-parse", "--abbrev-ref", "HEAD"])
    }

    pub(super) fn commit_at(&self, top: &Path, rev: &str) -> Option<String> {
        self.run(top, &["rev-parse", "--verify", "--quiet", rev])
            .ok()
    }

    pub fn newest_checkout(&self, edits: &[String]) -> Option<PathBuf> {
        let mut tops = HashMap::new();
        edits.iter().rev().find_map(|edit| {
            let (top, _) = self.locate(Path::new(edit), &mut tops)?;
            let linked = main_checkout(&top).is_some_and(|common| common != top);
            (linked && top.is_dir()).then_some(top)
        })
    }

    fn sites(&self, edits: &[String]) -> Sites {
        let (mut tops, mut commons) = (HashMap::new(), HashMap::<PathBuf, PathBuf>::new());
        let mut sites = Sites::new();
        for edit in edits {
            if let Some((top, rel)) = self.locate(Path::new(edit), &mut tops) {
                let common = commons
                    .entry(top.clone())
                    .or_insert_with(|| main_checkout(&top).unwrap_or_else(|| top.clone()))
                    .clone();
                sites.entry((common, top)).or_default().insert(rel);
            }
        }
        sites
    }

    pub(super) fn locate(
        &self,
        path: &Path,
        tops: &mut HashMap<PathBuf, Option<PathBuf>>,
    ) -> Option<(PathBuf, PathBuf)> {
        let name = path.file_name()?;
        let parent = path.ancestors().skip(1).find(|dir| dir.is_dir())?;
        let top = tops
            .entry(parent.to_path_buf())
            .or_insert_with(|| checkout_of(parent))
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
    ) -> Result<Option<OwnedGroup>, RpcError> {
        if !top.is_dir() {
            return Ok(None);
        }
        let skip = |err: String| {
            if is_late(&err) {
                Err(self.slow(err))
            } else {
                Ok(None)
            }
        };
        let branch = match self.branch_of(top) {
            Ok(branch) => branch,
            Err(err) => return skip(err),
        };
        let (base, name) = match self.group_base(top, &branch, written, starts) {
            Ok(found) => found,
            Err(err) if is_late(&err.message) => return Err(err),
            Err(_) => return Ok(None),
        };
        let mut files = match self.files_against(top, &base, None) {
            Ok(files) => files,
            Err(err) if is_late(&err.message) => return Err(self.slow(err.message)),
            Err(_) => return Ok(None),
        };
        files.retain(|file| !file.landed && written.contains(Path::new(&file.path)));
        if files.is_empty() {
            return Ok(None);
        }
        Ok(Some(OwnedGroup {
            repo: repo.display().to_string(),
            checkout: top.display().to_string(),
            branch,
            base: name.to_owned(),
            base_commit: base,
            files,
        }))
    }
}

fn refused_site() -> RpcError {
    invalid("unsafe_path", "not a checkout the Agent wrote in")
}

fn new_absent() -> FileContent {
    FileContent::Absent {
        revision: "absent".into(),
    }
}

fn group_status(old: &FileContent, new: &FileContent, renamed: bool) -> Option<ChangedStatus> {
    let unshown = |side: &FileContent| matches!(side, FileContent::Unshown { .. });
    if renamed {
        return Some(ChangedStatus::Renamed);
    }
    if *new == new_absent() {
        return Some(ChangedStatus::Deleted);
    }
    if *old == new_absent() {
        return Some(ChangedStatus::Added);
    }
    (unshown(old) || unshown(new) || old != new).then_some(ChangedStatus::Modified)
}

#[cfg(test)]
#[path = "owned_tests.rs"]
mod tests;
