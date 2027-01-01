use std::collections::BTreeSet;
use std::path::Path;

use rpc::RpcError;

use super::comparison::CONTENT_LIMIT;
use super::{Git, failed};

pub fn changes_ref(workstream: &str) -> String {
    format!("refs/roundup/changes/{workstream}")
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Side {
    pub blob: String,
    pub stored: bool,
}

impl Git {
    pub fn side_of_file(&self, repo: &Path, file: &Path) -> Result<Option<Side>, RpcError> {
        let Ok(meta) = std::fs::metadata(file) else {
            return Ok(None);
        };
        if !meta.is_file() {
            return Ok(None);
        }
        let stored = meta.len() <= CONTENT_LIMIT as u64;
        let path = file.display().to_string();
        let args: &[&str] = if stored {
            &["hash-object", "-w", "--no-filters", "--", &path]
        } else {
            &["hash-object", "--no-filters", "--", &path]
        };
        let blob = self.run(repo, args).map_err(failed)?;
        Ok(Some(Side { blob, stored }))
    }

    pub fn side_at_commit(
        &self,
        repo: &Path,
        commit: &str,
        path: &str,
    ) -> Result<Option<Side>, RpcError> {
        let spec = format!("{commit}:{path}");
        let Ok(blob) = self.run(repo, &["rev-parse", "--verify", "-q", &spec]) else {
            return Ok(None);
        };
        let size = self
            .run(repo, &["cat-file", "-s", &blob])
            .map_err(failed)?
            .parse::<u64>()
            .unwrap_or(0);
        Ok(Some(Side {
            blob,
            stored: size <= CONTENT_LIMIT as u64,
        }))
    }

    pub fn add_changes(
        &self,
        repo: &Path,
        workstream: &str,
        blobs: &[String],
    ) -> Result<(), RpcError> {
        let mut keep = self.kept_changes(repo, workstream);
        let before = keep.len();
        keep.extend(blobs.iter().cloned());
        if keep.len() == before {
            return Ok(());
        }
        self.keep_changes(repo, workstream, &keep.into_iter().collect::<Vec<_>>())
    }

    pub fn kept_changes(&self, repo: &Path, workstream: &str) -> BTreeSet<String> {
        let listing = self
            .run(repo, &["ls-tree", "--name-only", &changes_ref(workstream)])
            .unwrap_or_default();
        listing.lines().map(str::to_owned).collect()
    }

    pub fn keep_changes(
        &self,
        repo: &Path,
        workstream: &str,
        keep: &[String],
    ) -> Result<(), RpcError> {
        let keep: BTreeSet<String> = keep.iter().cloned().collect();
        if keep == self.kept_changes(repo, workstream) {
            return Ok(());
        }
        let reference = changes_ref(workstream);
        if keep.is_empty() {
            let _ = self.run(repo, &["update-ref", "-d", &reference]);
            return Ok(());
        }
        let rows: String = keep
            .iter()
            .map(|blob| format!("100644 blob {blob}\t{blob}\n"))
            .collect();
        let made = self
            .output(repo, &["mktree"], Some(&rows))
            .map_err(failed)?;
        if !made.status.success() {
            return Err(failed(String::from_utf8_lossy(&made.stderr).trim()));
        }
        let tree = String::from_utf8_lossy(&made.stdout).trim().to_owned();
        let commit = self
            .run(
                repo,
                &[
                    "-c",
                    "user.name=roundup",
                    "-c",
                    "user.email=roundup@localhost",
                    "-c",
                    "commit.gpgsign=false",
                    "commit-tree",
                    &tree,
                    "-m",
                    "roundup changes",
                ],
            )
            .map_err(failed)?;
        self.run(repo, &["update-ref", &reference, &commit])
            .map_err(failed)?;
        Ok(())
    }

    pub fn line_counts(
        &self,
        repo: &Path,
        before: Option<&str>,
        after: Option<&str>,
    ) -> (i64, i64) {
        const EMPTY: &str = "e69de29bb2d1d6434b8b29ae775ad8c2e48c5391";
        let listing = self
            .run(
                repo,
                &[
                    "diff",
                    "--numstat",
                    before.unwrap_or(EMPTY),
                    after.unwrap_or(EMPTY),
                ],
            )
            .unwrap_or_default();
        let mut fields = listing.split_whitespace();
        let mut count = || fields.next().and_then(|n| n.parse().ok()).unwrap_or(0);
        (count(), count())
    }

    pub fn compare_record_part(
        &self,
        repo: &Path,
        path: &str,
        before: Option<&str>,
        after: Option<&str>,
    ) -> Result<contracts::agent::FileComparison, RpcError> {
        use super::comparison::{Side as Held, file_content};
        use contracts::agent::{ChangedStatus, Unshown};
        let side = |blob: Option<&str>| match blob {
            None => Held::Absent,
            Some(blob) => self
                .change_blob(repo, blob)
                .map_or(Held::Unshown(Unshown::Oversize), Held::Bytes),
        };
        let status = match (before, after) {
            (None, _) => ChangedStatus::Added,
            (_, None) => ChangedStatus::Deleted,
            _ => ChangedStatus::Modified,
        };
        Ok(contracts::agent::FileComparison {
            base: before.unwrap_or_default().to_owned(),
            old_path: path.to_owned(),
            new_path: path.to_owned(),
            status: Some(status),
            old: file_content(side(before))?,
            new: file_content(side(after))?,
        })
    }

    pub fn change_blob(&self, repo: &Path, blob: &str) -> Option<Vec<u8>> {
        if blob.len() < 40 || !blob.bytes().all(|b| b.is_ascii_hexdigit()) {
            return None;
        }
        let output = self.output(repo, &["cat-file", "blob", blob], None).ok()?;
        output.status.success().then_some(output.stdout)
    }
}

#[cfg(test)]
#[path = "change_blobs_tests.rs"]
mod tests;
