use std::collections::{BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use contracts::agent::{ChangedFile, ChangedStatus};
use rpc::RpcError;

use super::{Git, failed};

/// Each judged file costs a few git reads.
pub(super) const JUDGED: usize = 200;

#[derive(Clone, PartialEq, Eq)]
struct Stamp(Vec<Option<(SystemTime, u64)>>);

type Entry = (PathBuf, String, Option<String>, String, String);

#[derive(Default)]
pub(super) struct Judged {
    landed: HashMap<Entry, (Stamp, bool)>,
    blobs: HashMap<(PathBuf, String), ((SystemTime, u64), String)>,
    inputs: HashMap<PathBuf, (Stamp, (String, String))>,
}

impl Judged {
    #[cfg(test)]
    pub(super) fn len(&self) -> usize {
        self.landed.len() + self.blobs.len() + self.inputs.len()
    }
}

pub(super) const KEPT: usize = 4096;

fn stat(path: &Path) -> Option<(SystemTime, u64)> {
    let meta = std::fs::metadata(path).ok()?;
    Some((meta.modified().ok()?, meta.len()))
}

fn git_dirs(dir: &Path) -> Option<(PathBuf, PathBuf)> {
    let dot = dir.join(".git");
    let git = if dot.is_file() {
        let text = std::fs::read_to_string(&dot).ok()?;
        dir.join(text.strip_prefix("gitdir:")?.trim())
    } else {
        dot
    };
    let common = match std::fs::read_to_string(git.join("commondir")) {
        Ok(text) => git.join(text.trim()),
        Err(_) => git.clone(),
    };
    Some((git, common))
}

pub(super) fn checkout_of(start: &Path) -> Option<PathBuf> {
    let start = std::fs::canonicalize(start).ok()?;
    start
        .ancestors()
        .find(|dir| git_dirs(dir).is_some_and(|(git, _)| git.join("HEAD").is_file()))
        .map(Path::to_path_buf)
}

pub(super) fn main_checkout(top: &Path) -> Option<PathBuf> {
    let common = std::fs::canonicalize(git_dirs(top)?.1).ok()?;
    (common.file_name()? == ".git")
        .then(|| common.parent().map(Path::to_path_buf))
        .flatten()
}

fn stamp_of(dir: &Path, names: &[&str]) -> Option<Vec<Option<(SystemTime, u64)>>> {
    let (git, common) = git_dirs(dir)?;
    let mut stamp = vec![
        stat(&git.join("HEAD")),
        stat(&git.join("index")),
        stat(&common.join("packed-refs")),
    ];
    if let Ok(head) = std::fs::read_to_string(git.join("HEAD"))
        && let Some(branch) = head.strip_prefix("ref:")
    {
        stamp.push(stat(&common.join(branch.trim())));
    }
    for name in names {
        for prefix in ["", "refs/", "refs/heads/", "refs/remotes/"] {
            stamp.push(stat(&common.join(format!("{prefix}{name}"))));
        }
    }
    Some(stamp)
}

impl Git {
    pub(super) fn kept_blob(&self, dir: &Path, path: &str) -> Option<String> {
        let now = stat(&dir.join(path))?;
        let kept = self.landed.lock().ok()?;
        let (was, blob) = kept.blobs.get(&(dir.to_path_buf(), path.to_owned()))?;
        (*was == now).then(|| blob.clone())
    }

    pub(super) fn keep_blob(&self, dir: &Path, path: &str, blob: &str) {
        let Some(now) = stat(&dir.join(path)) else {
            return;
        };
        if let Ok(mut kept) = self.landed.lock() {
            if kept.blobs.len() >= KEPT {
                kept.blobs.clear();
            }
            kept.blobs
                .insert((dir.to_path_buf(), path.to_owned()), (now, blob.to_owned()));
        }
    }

    pub(super) fn kept_inputs(&self, dir: &Path) -> Option<(String, String)> {
        let kept = self.landed.lock().ok()?;
        let (stamp, inputs) = kept.inputs.get(dir)?;
        let now = stamp_of(dir, &[&inputs.0, "origin/HEAD"])?;
        (stamp.0 == now).then(|| inputs.clone())
    }

    pub(super) fn keep_inputs(&self, dir: &Path, inputs: &(String, String)) {
        let Some(stamp) = stamp_of(dir, &[&inputs.0, "origin/HEAD"]) else {
            return;
        };
        if let Ok(mut kept) = self.landed.lock() {
            if kept.inputs.len() >= KEPT {
                kept.inputs.clear();
            }
            kept.inputs
                .insert(dir.to_path_buf(), (Stamp(stamp), inputs.clone()));
        }
    }

    pub(super) fn upstream(&self, project: &Path, base: &str) -> Option<String> {
        let name = format!("{base}@{{upstream}}");
        let found = self
            .run(
                project,
                &["rev-parse", "--abbrev-ref", "--symbolic-full-name", &name],
            )
            .ok()?;
        self.commit_at(project, &found).map(|_| found)
    }

    pub(super) fn unlanded_commits(
        &self,
        project: &Path,
        upstream: &str,
        tip: &str,
    ) -> Result<Vec<String>, RpcError> {
        let range = format!("{upstream}...{tip}");
        Ok(self
            .run(
                project,
                &["rev-list", "--right-only", "--cherry-pick", &range],
            )
            .map_err(failed)?
            .lines()
            .map(str::to_owned)
            .collect())
    }

    pub(super) fn mark_landed(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
        upstream: &str,
        files: &mut [ChangedFile],
    ) {
        if files.len() > JUDGED {
            return;
        }
        let stamp = stamp_of(dir, &[base, upstream]);
        for file in files.iter_mut() {
            let read = |ours: Option<&str>| {
                self.file_landed(dir, base, end, upstream, (&file.path, file.status), ours)
            };
            file.landed = self.kept(dir, base, end, upstream, file, stamp.as_ref(), read);
        }
    }

    pub(super) fn landed_paths(
        &self,
        dir: &Path,
        base: &str,
        upstream: &str,
        entries: &[(String, ChangedStatus)],
    ) -> BTreeSet<String> {
        if entries.len() > JUDGED {
            return BTreeSet::new();
        }
        let stamp = stamp_of(dir, &[base, upstream]);
        entries
            .iter()
            .filter(|(path, status)| {
                let read = |ours: Option<&str>| {
                    self.file_landed(dir, base, None, upstream, (path, *status), ours)
                };
                self.kept_path(dir, base, upstream, path, *status, stamp.as_ref(), read)
            })
            .map(|(path, _)| path.clone())
            .collect()
    }

    #[allow(clippy::too_many_arguments)]
    fn kept(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
        upstream: &str,
        file: &ChangedFile,
        stamp: Option<&Vec<Option<(SystemTime, u64)>>>,
        read: impl FnOnce(Option<&str>) -> bool,
    ) -> bool {
        let ours = if end.is_none() {
            file.blob.as_deref()
        } else {
            None
        };
        let entry = (
            dir.to_path_buf(),
            base.to_owned(),
            end.map(str::to_owned),
            upstream.to_owned(),
            format!("{:?}:{}", file.status, file.path),
        );
        self.keep(entry, dir, &file.path, end.is_none(), stamp, || read(ours))
    }

    #[allow(clippy::too_many_arguments)]
    fn kept_path(
        &self,
        dir: &Path,
        base: &str,
        upstream: &str,
        path: &str,
        status: ChangedStatus,
        stamp: Option<&Vec<Option<(SystemTime, u64)>>>,
        read: impl FnOnce(Option<&str>) -> bool,
    ) -> bool {
        let entry = (
            dir.to_path_buf(),
            base.to_owned(),
            None,
            upstream.to_owned(),
            format!("{status:?}:{path}"),
        );
        self.keep(entry, dir, path, true, stamp, || read(None))
    }

    fn keep(
        &self,
        entry: Entry,
        dir: &Path,
        path: &str,
        working: bool,
        stamp: Option<&Vec<Option<(SystemTime, u64)>>>,
        read: impl FnOnce() -> bool,
    ) -> bool {
        let Some(stamp) = stamp else { return read() };
        let mut stamp = stamp.clone();
        if working {
            stamp.push(stat(&dir.join(path)));
        }
        let stamp = Stamp(stamp);
        if let Ok(kept) = self.landed.lock()
            && let Some((was, landed)) = kept.landed.get(&entry)
            && *was == stamp
        {
            return *landed;
        }
        let landed = read();
        if let Ok(mut kept) = self.landed.lock() {
            if kept.landed.len() >= KEPT {
                kept.landed.clear();
            }
            kept.landed.insert(entry, (stamp, landed));
        }
        landed
    }

    fn file_landed(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
        upstream: &str,
        (path, status): (&str, ChangedStatus),
        blob: Option<&str>,
    ) -> bool {
        let spec = format!("{upstream}:{path}");
        let theirs = self
            .run(dir, &["rev-parse", "--verify", "--quiet", &spec])
            .ok();
        if status == ChangedStatus::Deleted {
            return theirs.is_none();
        }
        let Some(theirs) = theirs else { return false };
        let ours = match end {
            Some(end) => self.run(
                dir,
                &["rev-parse", "--verify", "--quiet", &format!("{end}:{path}")],
            ),
            None => match blob {
                Some(blob) => Ok(blob.to_owned()),
                None => self.run(dir, &["hash-object", "--", path]),
            },
        };
        if ours.is_ok_and(|ours| ours == theirs) {
            return true;
        }
        let started = self.run(
            dir,
            &[
                "rev-parse",
                "--verify",
                "--quiet",
                &format!("{base}:{path}"),
            ],
        );
        if started.is_ok_and(|started| started == theirs) {
            return false;
        }
        status == ChangedStatus::Modified && self.reverse_applies(dir, base, end, &spec, path)
    }

    fn reverse_applies(
        &self,
        dir: &Path,
        base: &str,
        end: Option<&str>,
        spec: &str,
        path: &str,
    ) -> bool {
        let mut diff = vec![
            "--no-optional-locks",
            "diff",
            "--no-color",
            "--no-ext-diff",
            base,
        ];
        diff.extend(end);
        diff.extend(["--", path]);
        let Ok(patch) = self.output(dir, &diff, None) else {
            return false;
        };
        let text = String::from_utf8_lossy(&patch.stdout);
        if !patch.status.success() || text.is_empty() || text.contains("GIT binary patch") {
            return false;
        }
        let Ok(content) = self.output(dir, &["cat-file", "blob", spec], None) else {
            return false;
        };
        let Ok(scratch) = tempfile::tempdir() else {
            return false;
        };
        let target = scratch.path().join(path);
        let written = target
            .parent()
            .is_some_and(|parent| std::fs::create_dir_all(parent).is_ok())
            && std::fs::write(&target, &content.stdout).is_ok();
        written
            && self
                .output(
                    scratch.path(),
                    &["apply", "-R", "--check", "-"],
                    Some(&text),
                )
                .is_ok_and(|checked| checked.status.success())
    }
}

#[cfg(test)]
#[path = "landed_tests.rs"]
mod tests;
