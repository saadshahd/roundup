//! `Git::state` still reads where `git2` cannot open the repository (reftable) or the
//! Project is on a Machine.

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use contracts::agent::{ChangedStatus, WorktreeState};
use git2::{
    BranchType, DiffOptions, ErrorCode, ObjectType, Oid, Repository, Status, StatusOptions,
    StatusShow, Tree,
};

use super::landed::JUDGED;
use super::removal::made_record;
use super::{Git, Worktree, canonical_path};
use facts::Commits;

const PATHS: usize = 64;
const UPSTREAM: usize = 2048;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Entry {
    pub(crate) index: char,
    pub(crate) work: char,
    pub(crate) from: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(crate) struct Changes {
    pub(crate) paths: BTreeSet<PathBuf>,
    pub(crate) index: bool,
    pub(crate) refs: bool,
    pub(crate) rescan: bool,
}

impl Changes {
    pub(crate) fn note_path(&mut self, path: &Path) {
        if self.paths.len() <= PATHS {
            self.paths.insert(path.to_owned());
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reads {
    pub(crate) scans: usize,
    pub(crate) paths: usize,
    pub(crate) counts: usize,
    pub(crate) patches: usize,
    pub(crate) shapes: usize,
    pub(crate) integrated: usize,
}

pub(crate) struct Fold {
    worktree: Worktree,
    root: PathBuf,
    entries: BTreeMap<String, Entry>,
    landed: BTreeMap<String, bool>,
    head_tree: Option<Oid>,
    branch: Option<Oid>,
    tips: Vec<Oid>,
    base: Option<Oid>,
    upstream: Option<Oid>,
    behind: u32,
    ahead: u32,
    integrated: bool,
    unread: usize,
    reads: Reads,
    commits: Arc<Commits>,
}

impl Git {
    pub(crate) fn fold(&self, worktree: &Worktree) -> Result<Fold, String> {
        if !matches!(self.remote(), Ok(None)) {
            return Err("the Project is on a Machine".into());
        }
        Fold::open(worktree, self.commits.clone()).map_err(|err| err.message().to_owned())
    }
}

impl Fold {
    fn open(worktree: &Worktree, commits: Arc<Commits>) -> Result<Self, git2::Error> {
        let mut fold = Self {
            worktree: worktree.clone(),
            root: canonical_path(&worktree.path),
            entries: BTreeMap::new(),
            landed: BTreeMap::new(),
            head_tree: None,
            branch: None,
            tips: Vec::new(),
            base: None,
            upstream: None,
            behind: 0,
            ahead: 0,
            integrated: false,
            unread: 0,
            reads: Reads::default(),
            commits,
        };
        fold.apply(&Changes {
            rescan: true,
            refs: true,
            ..Changes::default()
        })?;
        Ok(fold)
    }

    pub(crate) fn apply(&mut self, changes: &Changes) -> Result<(), git2::Error> {
        if *changes == Changes::default() {
            return Ok(());
        }
        let repo = Repository::open(&self.worktree.path)?;
        let mut moved = false;
        if changes.refs || changes.rescan {
            let (base, upstream) = (
                commit(&repo, &self.worktree.base),
                upstream(&repo, &self.worktree.base),
            );
            let branch = reference(&repo, &format!("refs/heads/{}", self.worktree.branch))?;
            let tips = tips(&repo, &self.worktree, branch)?;
            moved = (base, upstream) != (self.base, self.upstream);
            let counted = !moved && tips == self.tips && base.is_some();
            (self.base, self.upstream, self.branch) = (base, upstream, branch);
            self.tips = tips;
            if changes.rescan || !counted {
                self.count(&repo)?;
            }
        }
        let head_tree = if changes.refs || changes.index || changes.rescan {
            found(repo.head())?
                .map(|head| head.peel_to_tree().map(|tree| tree.id()))
                .transpose()?
        } else {
            self.head_tree
        };
        let whole = changes.rescan || changes.index || changes.paths.len() > PATHS;
        if whole || head_tree != self.head_tree {
            self.head_tree = head_tree;
            self.entries = scan(&repo, &[])?;
            self.reads.scans += 1;
            moved = true;
        } else {
            for path in &changes.paths {
                self.read_path(&repo, path)?;
            }
        }
        if moved {
            self.landed.clear();
        }
        self.judge(&repo);
        Ok(())
    }

    pub(crate) fn state(&self) -> WorktreeState {
        let mut landed = Vec::new();
        let mut pending = 0;
        for path in self.entries.keys().filter(|path| !is_roundup(path)) {
            if self.landed.get(path) == Some(&true) {
                landed.push(path.clone());
            } else {
                pending += 1;
            }
        }
        WorktreeState {
            ci: None,
            pr: None,
            integrated: self.integrated.then_some(true),
            evidence: None,
            ahead: self.ahead,
            behind: self.behind,
            dirty: pending != 0,
            landed,
        }
    }

    pub(crate) fn branch_tip(&self) -> Option<String> {
        self.branch.map(|oid| oid.to_string())
    }

    #[cfg(test)]
    pub(crate) fn reads(&self) -> Reads {
        self.reads
    }

    /// Also reads a rename's other side, so git2 pairs it again.
    fn read_path(&mut self, repo: &Repository, path: &Path) -> Result<(), git2::Error> {
        let Ok(relative) = path
            .strip_prefix(&self.root)
            .or_else(|_| path.strip_prefix(&self.worktree.path))
        else {
            return Ok(());
        };
        let relative = relative.to_string_lossy().into_owned();
        if relative.is_empty() || relative == ".git" || relative.starts_with(".git/") {
            return Ok(());
        }
        let mut specs = vec![relative.clone()];
        for (path, entry) in &self.entries {
            if let Some(from) = &entry.from {
                if under(path, &relative) {
                    specs.push(from.clone());
                } else if under(from, &relative) {
                    specs.push(path.clone());
                }
            }
        }
        let read = scan(repo, &specs)?;
        self.reads.paths += 1;
        let gone: Vec<String> = self
            .entries
            .iter()
            .filter(|(path, entry)| {
                specs.iter().any(|spec| {
                    under(path, spec) || entry.from.as_ref().is_some_and(|from| under(from, spec))
                })
            })
            .map(|(path, _)| path.clone())
            .collect();
        for path in gone {
            self.entries.remove(&path);
            self.landed.remove(&path);
        }
        for (path, entry) in read {
            self.landed.remove(&path);
            self.entries.insert(path, entry);
        }
        Ok(())
    }

    fn count(&mut self, repo: &Repository) -> Result<(), git2::Error> {
        self.reads.counts += 1;
        let tips = &self.tips;
        let mut unread = 0;
        (self.behind, self.ahead) = if tips.is_empty() {
            (0, 0)
        } else if let Some(upstream) = self.upstream {
            let mut unlanded = BTreeSet::new();
            for tip in tips {
                let read = unlanded_commits(repo, &self.commits, &mut self.reads, upstream, *tip)?;
                unread = unread.max(read.unread);
                unlanded.extend(read.commits);
            }
            let behind = match self.base {
                Some(base) => walk(repo, &[base], tips)?.len(),
                None => 0,
            };
            (number(behind), number(unlanded.len()))
        } else if let Some(base) = self.base {
            (
                number(walk(repo, &[base], tips)?.len()),
                number(walk(repo, tips, &[base])?.len()),
            )
        } else {
            (
                0,
                number(beyond_every_ref(repo, &self.worktree.branch, tips)?),
            )
        };
        self.integrated = match (self.branch, self.upstream.or(self.base)) {
            (Some(branch), Some(target)) => {
                self.commits
                    .integrated(repo, &mut self.reads, branch, target)?
            }
            _ => false,
        };
        if unread > 0 && self.unread == 0 {
            log::info!(
                "worktree fold: {}: {unread} upstream commits past the oldest {UPSTREAM} unread; ahead counts their patches unlanded",
                self.worktree.path.display()
            );
        }
        self.unread = unread;
        Ok(())
    }

    fn judge(&mut self, repo: &Repository) {
        let entries: Vec<(&String, &Entry)> = self
            .entries
            .iter()
            .filter(|(path, _)| !is_roundup(path))
            .collect();
        let (Some(base), Some(upstream)) = (self.base, self.upstream) else {
            self.landed.clear();
            return;
        };
        if entries.is_empty() || entries.len() > JUDGED {
            self.landed.clear();
            return;
        }
        if entries
            .iter()
            .all(|(path, _)| self.landed.contains_key(*path))
        {
            return;
        }
        let trees = repo
            .find_commit(base)
            .and_then(|c| c.tree())
            .and_then(|base| Ok((base, repo.find_commit(upstream)?.tree()?)));
        let Ok((base, upstream)) = trees else {
            self.landed.clear();
            return;
        };
        let judged: Vec<(String, bool)> = entries
            .into_iter()
            .filter(|(path, _)| !self.landed.contains_key(*path))
            .map(|(path, entry)| {
                let kind = self.kind(path, entry);
                (
                    path.clone(),
                    self.file_landed(repo, &base, &upstream, path, kind),
                )
            })
            .collect();
        self.landed.extend(judged);
    }

    fn kind(&self, path: &str, entry: &Entry) -> ChangedStatus {
        if entry.index == '?' {
            ChangedStatus::Untracked
        } else if (entry.index == 'D' || entry.work == 'D') && !self.root.join(path).exists() {
            ChangedStatus::Deleted
        } else {
            ChangedStatus::Modified
        }
    }

    fn file_landed(
        &self,
        repo: &Repository,
        base: &Tree<'_>,
        upstream: &Tree<'_>,
        path: &str,
        kind: ChangedStatus,
    ) -> bool {
        let theirs = upstream.get_path(Path::new(path)).ok().map(|e| e.id());
        if kind == ChangedStatus::Deleted {
            return theirs.is_none();
        }
        let Some(theirs) = theirs else { return false };
        if Oid::hash_file(ObjectType::Blob, self.root.join(path)).is_ok_and(|ours| ours == theirs) {
            return true;
        }
        if base
            .get_path(Path::new(path))
            .is_ok_and(|started| started.id() == theirs)
        {
            return false;
        }
        kind == ChangedStatus::Modified && reverse_applies(repo, base, upstream, path)
    }
}

fn reverse_applies(repo: &Repository, base: &Tree<'_>, upstream: &Tree<'_>, path: &str) -> bool {
    let mut options = DiffOptions::new();
    options
        .pathspec(path)
        .disable_pathspec_match(true)
        .reverse(true);
    let Ok(diff) = repo.diff_tree_to_workdir_with_index(Some(base), Some(&mut options)) else {
        return false;
    };
    let text = (0..diff.deltas().len()).all(|index| {
        git2::Patch::from_diff(&diff, index)
            .ok()
            .flatten()
            .is_some_and(|patch| !patch.delta().flags().is_binary())
    });
    diff.deltas().len() > 0 && text && repo.apply_to_tree(upstream, &diff, None).is_ok()
}

fn scan(repo: &Repository, specs: &[String]) -> Result<BTreeMap<String, Entry>, git2::Error> {
    let mut options = StatusOptions::new();
    options
        .show(StatusShow::IndexAndWorkdir)
        .include_untracked(true)
        .recurse_untracked_dirs(true)
        .include_ignored(false)
        .renames_head_to_index(true);
    for spec in specs {
        options.pathspec(spec);
    }
    options.disable_pathspec_match(!specs.is_empty());
    let statuses = repo.statuses(Some(&mut options))?;
    let mut conflicts = None;
    let mut entries = BTreeMap::new();
    for status in statuses.iter() {
        let flags = status.status();
        let renamed = status
            .head_to_index()
            .filter(|_| flags.is_index_renamed())
            .map(|delta| {
                (
                    lossy(delta.new_file().path()),
                    lossy(delta.old_file().path()),
                )
            });
        let (path, from) = match renamed {
            Some((path, from)) => (path, Some(from)),
            None => (
                String::from_utf8_lossy(status.path_bytes()).into_owned(),
                None,
            ),
        };
        let (index, work) = if flags.is_conflicted() {
            let conflicts = match &mut conflicts {
                Some(conflicts) => conflicts,
                None => conflicts.insert(conflict_letters(repo)?),
            };
            conflicts.get(&path).copied().unwrap_or(('U', 'U'))
        } else {
            letters(flags)
        };
        if (index, work) != (' ', ' ') {
            entries.insert(path, Entry { index, work, from });
        }
    }
    Ok(entries)
}

fn lossy(path: Option<&Path>) -> String {
    path.map(|path| path.to_string_lossy().into_owned())
        .unwrap_or_default()
}

fn letters(flags: Status) -> (char, char) {
    let staged = Status::INDEX_NEW
        | Status::INDEX_MODIFIED
        | Status::INDEX_DELETED
        | Status::INDEX_RENAMED
        | Status::INDEX_TYPECHANGE;
    if flags.is_wt_new() && !flags.intersects(staged) {
        return ('?', '?');
    }
    if flags.is_ignored() {
        return (' ', ' ');
    }
    let index = [
        (Status::INDEX_NEW, 'A'),
        (Status::INDEX_MODIFIED, 'M'),
        (Status::INDEX_DELETED, 'D'),
        (Status::INDEX_RENAMED, 'R'),
        (Status::INDEX_TYPECHANGE, 'T'),
    ];
    let work = [
        (Status::WT_MODIFIED, 'M'),
        (Status::WT_DELETED, 'D'),
        (Status::WT_RENAMED, 'R'),
        (Status::WT_TYPECHANGE, 'T'),
    ];
    let pick = |table: &[(Status, char)]| {
        table
            .iter()
            .find(|(flag, _)| flags.contains(*flag))
            .map_or(' ', |(_, letter)| *letter)
    };
    (pick(&index), pick(&work))
}

fn conflict_letters(repo: &Repository) -> Result<HashMap<String, (char, char)>, git2::Error> {
    let mut letters = HashMap::new();
    for conflict in repo.index()?.conflicts()? {
        let conflict = conflict?;
        let stages = [&conflict.ancestor, &conflict.our, &conflict.their];
        let Some(entry) = stages.iter().find_map(|stage| stage.as_ref()) else {
            continue;
        };
        let pair = match stages.map(Option::is_some) {
            [true, false, false] => ('D', 'D'),
            [false, true, false] => ('A', 'U'),
            [true, true, false] => ('U', 'D'),
            [false, false, true] => ('U', 'A'),
            [true, false, true] => ('D', 'U'),
            [false, true, true] => ('A', 'A'),
            _ => ('U', 'U'),
        };
        letters.insert(String::from_utf8_lossy(&entry.path).into_owned(), pair);
    }
    Ok(letters)
}

fn under(path: &str, spec: &str) -> bool {
    path.strip_prefix(spec)
        .is_some_and(|rest| rest.is_empty() || rest.starts_with('/'))
}

fn is_roundup(path: &str) -> bool {
    path.starts_with(".roundup/")
}

fn number(count: usize) -> u32 {
    count.try_into().unwrap_or(u32::MAX)
}

fn found<T>(result: Result<T, git2::Error>) -> Result<Option<T>, git2::Error> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(err) if err.code() == ErrorCode::NotFound || err.code() == ErrorCode::UnbornBranch => {
            Ok(None)
        }
        Err(err) => Err(err),
    }
}

fn reference(repo: &Repository, name: &str) -> Result<Option<Oid>, git2::Error> {
    Ok(found(repo.find_reference(name).and_then(|r| r.resolve()))?.and_then(|r| r.target()))
}

fn commit(repo: &Repository, name: &str) -> Option<Oid> {
    repo.revparse_single(&format!("{name}^{{commit}}"))
        .ok()
        .map(|object| object.id())
}

fn upstream(repo: &Repository, base: &str) -> Option<Oid> {
    let branch = repo.find_branch(base, BranchType::Local).ok()?;
    Some(branch.upstream().ok()?.get().peel_to_commit().ok()?.id())
}

fn tips(
    repo: &Repository,
    worktree: &Worktree,
    branch: Option<Oid>,
) -> Result<Vec<Oid>, git2::Error> {
    let mut tips: Vec<Oid> = branch.into_iter().collect();
    if let Some(made) = found(repo.find_reference(&made_record(worktree)))?
        && let Ok(Some(name)) = made.symbolic_target()
    {
        tips.extend(reference(repo, name)?);
    }
    if let Some(head) = found(repo.head())? {
        tips.push(head.peel_to_commit()?.id());
    }
    let mut seen = HashSet::new();
    tips.retain(|tip| seen.insert(*tip));
    Ok(tips)
}

fn walk(repo: &Repository, from: &[Oid], not: &[Oid]) -> Result<Vec<Oid>, git2::Error> {
    let mut walk = repo.revwalk()?;
    for oid in from {
        walk.push(*oid)?;
    }
    for oid in not {
        walk.hide(*oid)?;
    }
    walk.collect()
}

fn beyond_every_ref(repo: &Repository, branch: &str, tips: &[Oid]) -> Result<usize, git2::Error> {
    let mut walk = repo.revwalk()?;
    for oid in tips {
        walk.push(*oid)?;
    }
    let own = format!("refs/heads/{branch}");
    for other in repo.branches(Some(BranchType::Local))? {
        let (other, _) = other?;
        if other.get().name_bytes() != own.as_bytes()
            && let Some(oid) = other.get().target()
        {
            walk.hide(oid)?;
        }
    }
    walk.hide_glob("refs/remotes/*")?;
    walk.hide_glob("refs/tags/*")?;
    Ok(walk.count())
}

pub(super) fn integrated(
    repo: &Repository,
    commits: &Commits,
    reads: &mut Reads,
    branch: Oid,
    target: Oid,
) -> Result<bool, git2::Error> {
    if walk(repo, &[branch], &[target])?.is_empty() {
        return Ok(false);
    }
    if unlanded_commits(repo, commits, reads, target, branch)?
        .commits
        .is_empty()
    {
        return Ok(true);
    }
    let (ours, theirs) = (repo.find_commit(target)?, repo.find_commit(branch)?);
    let merged = repo.merge_commits(&ours, &theirs, None)?;
    if merged.has_conflicts() {
        return Ok(false);
    }
    // Compared in memory: the fold writes no object.
    let changed = repo.diff_tree_to_index(Some(&ours.tree()?), Some(&merged), None)?;
    Ok(changed.deltas().len() == 0)
}

#[derive(Default)]
struct Unlanded {
    commits: Vec<Oid>,
    unread: usize,
}

fn unlanded_commits(
    repo: &Repository,
    commits: &Commits,
    reads: &mut Reads,
    upstream: Oid,
    tip: Oid,
) -> Result<Unlanded, git2::Error> {
    let ours = walk(repo, &[tip], &[upstream])?;
    if ours.is_empty() {
        return Ok(Unlanded::default());
    }
    let theirs = walk(repo, &[upstream], &[tip])?;
    let mut shapes = HashSet::new();
    for oid in &ours {
        shapes.extend(commits.shape(repo, *oid, reads)?);
    }
    let mut landed = HashSet::new();
    for oid in theirs.iter().rev().take(UPSTREAM) {
        if commits
            .shape(repo, *oid, reads)?
            .is_some_and(|shape| shapes.contains(&shape))
        {
            landed.extend(commits.patch_id(repo, *oid, reads)?);
        }
    }
    let mut unlanded = Vec::new();
    for oid in ours {
        if !commits
            .patch_id(repo, oid, reads)?
            .is_some_and(|id| landed.contains(&id))
        {
            unlanded.push(oid);
        }
    }
    Ok(Unlanded {
        commits: unlanded,
        unread: theirs.len().saturating_sub(UPSTREAM),
    })
}

/// None for a merge, which git never matches by patch.
pub(super) fn patch_id(repo: &Repository, oid: Oid) -> Result<Option<Oid>, git2::Error> {
    let mut options = DiffOptions::new();
    options.show_binary(true);
    let diff = commit_diff(repo, oid, &mut options)?;
    diff.map(|diff| diff.patchid(None)).transpose()
}

pub(super) fn shape(repo: &Repository, oid: Oid) -> Result<Option<u64>, git2::Error> {
    let commit = repo.find_commit(oid)?;
    let parent = match commit.parent_count() {
        0 => None,
        1 => Some(commit.parent(0)?.tree()?),
        _ => return Ok(None),
    };
    let mut paths = Vec::new();
    changed_paths(
        repo,
        parent.as_ref(),
        Some(&commit.tree()?),
        &mut Vec::new(),
        &mut paths,
    )?;
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for path in &paths {
        for byte in path.iter().chain(&[0]) {
            hash = (hash ^ u64::from(*byte)).wrapping_mul(0x0100_0000_01b3);
        }
    }
    Ok(Some(hash))
}

fn changed_paths(
    repo: &Repository,
    old: Option<&Tree>,
    new: Option<&Tree>,
    prefix: &mut Vec<u8>,
    out: &mut Vec<Vec<u8>>,
) -> Result<(), git2::Error> {
    let entries = |tree: Option<&Tree>| -> BTreeMap<Vec<u8>, (Oid, i32, Option<ObjectType>)> {
        tree.into_iter()
            .flat_map(Tree::iter)
            .map(|e| (e.name_bytes().to_vec(), (e.id(), e.filemode(), e.kind())))
            .collect()
    };
    let (old, new) = (entries(old), entries(new));
    let names: BTreeSet<&Vec<u8>> = old.keys().chain(new.keys()).collect();
    for name in names {
        let (before, after) = (old.get(name), new.get(name));
        if before == after {
            continue;
        }
        let subtree = |entry: Option<&(Oid, i32, Option<ObjectType>)>| {
            entry
                .filter(|(_, _, kind)| *kind == Some(ObjectType::Tree))
                .map(|(id, _, _)| repo.find_tree(*id))
                .transpose()
        };
        let is_file = |entry: Option<&(Oid, i32, Option<ObjectType>)>| {
            entry.is_some_and(|(_, _, kind)| *kind != Some(ObjectType::Tree))
        };
        let len = prefix.len();
        prefix.extend_from_slice(name);
        if is_file(before) || is_file(after) {
            out.push(prefix.clone());
        }
        let (before, after) = (subtree(before)?, subtree(after)?);
        if before.is_some() || after.is_some() {
            prefix.push(b'/');
            changed_paths(repo, before.as_ref(), after.as_ref(), prefix, out)?;
        }
        prefix.truncate(len);
    }
    Ok(())
}

fn commit_diff<'repo>(
    repo: &'repo Repository,
    oid: Oid,
    options: &mut DiffOptions,
) -> Result<Option<git2::Diff<'repo>>, git2::Error> {
    let commit = repo.find_commit(oid)?;
    let parent = match commit.parent_count() {
        0 => None,
        1 => Some(commit.parent(0)?.tree()?),
        _ => return Ok(None),
    };
    repo.diff_tree_to_tree(parent.as_ref(), Some(&commit.tree()?), Some(options))
        .map(Some)
}

#[path = "facts.rs"]
pub(super) mod facts;

#[cfg(test)]
#[path = "fold_tests.rs"]
pub(super) mod tests;
