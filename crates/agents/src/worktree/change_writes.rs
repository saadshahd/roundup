use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::{Path, PathBuf};

use super::change_blobs::Side;
use super::comparison::CONTENT_LIMIT;
use super::landed::main_checkout;
use super::shell_calls::Before;
use super::{Git, Starts};

const COMMITS: [&str; 3] = ["commit:", "commit (amend):", "commit (initial):"];
const OPERATIONS: [&str; 7] = [
    "MERGE_HEAD",
    "CHERRY_PICK_HEAD",
    "REVERT_HEAD",
    "REBASE_HEAD",
    "rebase-merge",
    "rebase-apply",
    "SQUASH_MSG",
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ChangeWrite {
    pub repo: PathBuf,
    pub top: PathBuf,
    pub path: String,
    pub before: Option<Side>,
    pub after: Option<Side>,
}

impl ChangeWrite {
    pub fn too_large(&self) -> bool {
        [&self.before, &self.after]
            .into_iter()
            .flatten()
            .any(|side| !side.stored)
    }

    pub fn stored(&self) -> Vec<String> {
        [&self.before, &self.after]
            .into_iter()
            .flatten()
            .filter(|side| side.stored)
            .map(|side| side.blob.clone())
            .collect()
    }
}

#[derive(Default)]
pub(super) struct Mark {
    head: Option<String>,
    log: Vec<(String, String)>,
    stash: Option<String>,
    unmerged: BTreeSet<String>,
    operation: bool,
    dirty: BTreeMap<String, Option<Side>>,
}

fn blob_of(side: &Option<Side>) -> Option<&str> {
    side.as_ref().map(|side| side.blob.as_str())
}

impl Git {
    pub fn mark_before(&self, before: &mut Before) {
        let dirty: Vec<PathBuf> = before
            .listing
            .iter()
            .filter(|(_, blob)| blob.is_some())
            .map(|(path, _)| path.clone())
            .collect();
        for (top, _) in before.starts.clone() {
            let mut mark = self.mark_of(&top);
            let files: Vec<&PathBuf> = dirty.iter().filter(|path| path.starts_with(&top)).collect();
            mark.dirty = self.hash_files(&top, &files);
            before.marks.insert(top, mark);
        }
    }

    pub fn shell_writes(
        &self,
        project: &Path,
        before: &Before,
        changed: &[String],
        others: &HashSet<String>,
    ) -> Vec<ChangeWrite> {
        let project = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        let mut writes = Vec::new();
        for (top, _) in &before.starts {
            let Some(mark) = before.marks.get(top) else {
                continue;
            };
            let repo = main_checkout(top).unwrap_or_else(|| top.clone());
            if !repo.starts_with(&project) {
                continue;
            }
            let files: Vec<String> = changed
                .iter()
                .filter(|path| !others.contains(*path))
                .filter_map(|path| Path::new(path).strip_prefix(top).ok())
                .filter_map(|rel| rel.to_str().map(str::to_owned))
                .collect();
            for (path, (old, new)) in self.top_writes(top, mark, &files) {
                if others.contains(&top.join(&path).display().to_string()) {
                    continue;
                }
                writes.push(ChangeWrite {
                    repo: repo.clone(),
                    top: top.clone(),
                    path,
                    before: old,
                    after: new,
                });
            }
        }
        writes
    }

    pub fn file_pre(&self, project: &Path, file: &str) -> Option<Option<Side>> {
        let (top, _, rel) = self.place(project, Path::new(file))?;
        let unmerged = self
            .run(&top, &["ls-files", "-u", "--", &rel])
            .is_ok_and(|listed| !listed.is_empty());
        let side = if unmerged {
            self.side_at_commit(&top, "HEAD", &rel).ok().flatten()
        } else {
            self.side_of_file(&top, Path::new(file)).ok().flatten()
        };
        Some(side)
    }

    pub fn file_write(
        &self,
        project: &Path,
        file: &str,
        pre: Option<Option<Side>>,
        starts: &Starts,
    ) -> Option<ChangeWrite> {
        let (top, repo, rel) = self.place(project, Path::new(file))?;
        let before = pre.unwrap_or_else(|| {
            let start = starts
                .iter()
                .find(|(each, _)| *each == top)
                .map_or("HEAD", |(_, head)| head.as_str());
            self.side_at_commit(&top, start, &rel).ok().flatten()
        });
        let after = self.side_of_file(&top, Path::new(file)).ok().flatten();
        (blob_of(&before) != blob_of(&after)).then_some(ChangeWrite {
            repo,
            top,
            path: rel,
            before,
            after,
        })
    }

    pub fn earlier_write(
        &self,
        project: &Path,
        file: &str,
        starts: &Starts,
        agent: &str,
        branch: Option<&str>,
    ) -> Option<ChangeWrite> {
        let path = Path::new(file);
        let (top, repo, rel, present) = match self.place(project, path) {
            Some((top, repo, rel)) => (top, repo, rel, true),
            None => {
                let (top, _) = starts.iter().find(|(top, _)| path.starts_with(top))?;
                let rel = path.strip_prefix(top).ok()?.to_str()?.to_owned();
                let repo = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
                (top.clone(), repo, rel, false)
            }
        };
        let (_, start) = starts.iter().find(|(each, _)| *each == top)?;
        let before = self.side_at_commit(&repo, start, &rel).ok()?;
        let after = if present {
            self.side_of_file(&top, path).ok()?
        } else {
            let saved = super::saved_ref(agent);
            let branch = branch.map(|name| format!("refs/heads/{name}"));
            let tip = [Some(saved), branch]
                .into_iter()
                .flatten()
                .find(|name| self.commit_at(&repo, name).is_some())?;
            self.side_at_commit(&repo, &tip, &rel).ok()?
        };
        (blob_of(&before) != blob_of(&after)).then_some(ChangeWrite {
            repo,
            top,
            path: rel,
            before,
            after,
        })
    }

    fn place(&self, project: &Path, file: &Path) -> Option<(PathBuf, PathBuf, String)> {
        let project = std::fs::canonicalize(project).unwrap_or_else(|_| project.to_path_buf());
        let (top, rel) = self.locate(file, &mut HashMap::new())?;
        let repo = main_checkout(&top).unwrap_or_else(|| top.clone());
        if !repo.starts_with(&project) {
            return None;
        }
        let rel = rel.to_str()?.to_owned();
        let ignored = self
            .output(&top, &["check-ignore", "-q", "--", &rel], None)
            .is_ok_and(|out| out.status.success());
        (!ignored).then_some((top, repo, rel))
    }

    fn mark_of(&self, top: &Path) -> Mark {
        let log = self
            .run_raw(top, &["reflog", "show", "--format=%H%x09%gs", "HEAD"])
            .unwrap_or_default()
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(sha, subject)| (sha.to_owned(), subject.to_owned()))
            .collect();
        let unmerged = self
            .run_raw(top, &["ls-files", "-u", "-z"])
            .unwrap_or_default()
            .split('\0')
            .filter_map(|entry| entry.split_once('\t'))
            .map(|(_, path)| path.to_owned())
            .collect();
        let operation = self
            .run(top, &["rev-parse", "--absolute-git-dir"])
            .is_ok_and(|git| {
                OPERATIONS
                    .iter()
                    .any(|name| Path::new(&git).join(name).exists())
            });
        Mark {
            head: self.commit_at(top, "HEAD"),
            log,
            stash: self.commit_at(top, "refs/stash"),
            unmerged,
            operation,
            dirty: BTreeMap::new(),
        }
    }

    fn hash_files(&self, top: &Path, files: &[&PathBuf]) -> BTreeMap<String, Option<Side>> {
        let mut sides = BTreeMap::new();
        let mut small = Vec::new();
        for file in files {
            let Ok(rel) = file.strip_prefix(top) else {
                continue;
            };
            let Some(rel) = rel.to_str() else { continue };
            let Ok(meta) = std::fs::metadata(file) else {
                sides.insert(rel.to_owned(), None);
                continue;
            };
            if !meta.is_file() {
                continue;
            }
            if meta.len() > CONTENT_LIMIT as u64 || file.to_string_lossy().contains('\n') {
                sides.insert(rel.to_owned(), self.side_of_file(top, file).ok().flatten());
            } else {
                small.push((rel.to_owned(), file.display().to_string()));
            }
        }
        let stdin: String = small.iter().map(|(_, file)| format!("{file}\n")).collect();
        let hashed = self
            .output(
                top,
                &["hash-object", "-w", "--no-filters", "--stdin-paths"],
                Some(&stdin),
            )
            .ok()
            .filter(|out| out.status.success())
            .map(|out| String::from_utf8_lossy(&out.stdout).into_owned())
            .unwrap_or_default();
        for ((rel, _), blob) in small.into_iter().zip(hashed.lines()) {
            sides.insert(
                rel,
                Some(Side {
                    blob: blob.to_owned(),
                    stored: true,
                }),
            );
        }
        sides
    }

    fn top_writes(
        &self,
        top: &Path,
        mark: &Mark,
        files: &[String],
    ) -> BTreeMap<String, (Option<Side>, Option<Side>)> {
        let now = self.mark_of(top);
        let fresh = now.log.len().saturating_sub(mark.log.len());
        let entries = now.log.get(..fresh).unwrap_or(&[]);
        let mut found = BTreeMap::new();
        let disk = |path: &str| self.side_of_file(top, &top.join(path)).ok().flatten();
        let before_call = |path: &str| match mark.dirty.get(path) {
            Some(side) => side.clone(),
            None => mark
                .head
                .as_deref()
                .and_then(|head| self.side_at_commit(top, head, path).ok().flatten()),
        };
        let mut keep = |path: &str, after: Option<Side>| {
            let before = before_call(path);
            if blob_of(&before) != blob_of(&after) {
                found.insert(path.to_owned(), (before, after));
            }
        };
        if entries
            .iter()
            .any(|(_, subject)| subject.starts_with("commit (merge):"))
        {
            for path in files.iter().filter(|path| mark.unmerged.contains(*path)) {
                keep(path, disk(path));
            }
        } else if !entries.is_empty() {
            for (sha, _) in entries
                .iter()
                .rev()
                .filter(|(_, subject)| COMMITS.iter().any(|kind| subject.starts_with(kind)))
            {
                let listed = self
                    .run_raw(
                        top,
                        &[
                            "diff-tree",
                            "--root",
                            "--no-commit-id",
                            "--name-only",
                            "-r",
                            "-z",
                            sha,
                        ],
                    )
                    .unwrap_or_default();
                for path in listed.split('\0').filter(|path| !path.is_empty()) {
                    let after = self.side_at_commit(top, sha, path).ok().flatten();
                    keep(path, after);
                }
            }
            for path in files {
                let head = now
                    .head
                    .as_deref()
                    .and_then(|head| self.side_at_commit(top, head, path).ok().flatten());
                let after = disk(path);
                if blob_of(&head) != blob_of(&after) {
                    keep(path, after);
                }
            }
        } else if now.operation || mark.operation {
            for path in files.iter().filter(|path| !now.unmerged.contains(*path)) {
                let after = disk(path);
                if blob_of(&after) != self.index_blob(top, path).as_deref() {
                    keep(path, after);
                }
            }
        } else {
            for path in files {
                keep(path, disk(path));
            }
        }
        if now.stash != mark.stash {
            for stashed in [&mark.stash, &now.stash].into_iter().flatten() {
                let listed = self
                    .run_raw(
                        top,
                        &["diff", "--name-only", "-z", &format!("{stashed}^"), stashed],
                    )
                    .unwrap_or_default();
                for path in listed.split('\0') {
                    found.remove(path);
                }
            }
        }
        found
    }

    fn index_blob(&self, top: &Path, path: &str) -> Option<String> {
        let staged = self
            .run_raw(top, &["ls-files", "-s", "-z", "--", path])
            .ok()?;
        let (meta, _) = staged.split('\0').next()?.split_once('\t')?;
        let mut parts = meta.split_whitespace();
        let (_, blob, stage) = (parts.next()?, parts.next()?, parts.next()?);
        (stage == "0").then(|| blob.to_owned())
    }
}

#[cfg(test)]
#[path = "change_writes_tests.rs"]
mod tests;
