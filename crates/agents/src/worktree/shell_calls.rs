//! OSW1, OSW2: the files a shell or REPL call changed, read as the difference between two listings
//! of the checkouts it can reach, taken at its `PreToolUse` and its `PostToolUse`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::{Git, reads};

/// Each absolute path a checkout lists as differing from its Base, with git's blob id of the file
/// on disk (none when it is gone). A path a listing omits equals the Base there.
pub type Listing = BTreeMap<PathBuf, Option<String>>;

/// One listing and the commit HEAD stood at in each checkout it was taken of.
#[derive(Default)]
pub struct Before {
    listing: Listing,
    pub starts: Vec<(PathBuf, String)>,
}

impl Git {
    /// The listing of the checkout `start` sits in and of each checkout the absolute `edits` sit in.
    /// The working directory of the call is never an input (OSW2).
    pub fn list_before(&self, start: &Path, edits: &[String]) -> Before {
        let mut tops = self.written_tops(edits);
        let found = self.reads.top_of(start).or_else(|| {
            let top = self
                .run(start, &["rev-parse", "--show-toplevel"])
                .ok()
                .and_then(|top| std::fs::canonicalize(top).ok())?;
            self.reads.keep_top(start, &top);
            Some(top)
        });
        if let Some(top) = found
            && !tops.contains(&top)
        {
            tops.push(top);
        }
        let mut before = Before::default();
        for top in tops {
            let (head, listing) = self.listed_before(&top);
            if let Some(head) = head {
                before.starts.push((top.clone(), head));
            }
            before.listing.extend(listing);
        }
        before
    }

    /// The absolute paths whose listing differs between `before` and now, in the checkouts `before`
    /// was taken of; a checkout git cannot list now changed nothing.
    pub fn changed_since(&self, before: &Before) -> Vec<String> {
        let mut listed: Vec<&Path> = Vec::new();
        let mut now = Listing::new();
        for (top, _) in &before.starts {
            if let Some(listing) = self.list_checkout(top) {
                listed.push(top);
                now.extend(listing);
            }
        }
        let listed = |path: &Path| listed.iter().any(|top| path.starts_with(top));
        let mut changed: Vec<String> = before
            .listing
            .keys()
            .filter(|path| listed(path))
            .chain(now.keys())
            .filter(|path| before.listing.get(*path) != now.get(*path))
            .map(|path| path.display().to_string())
            .collect();
        changed.sort();
        changed.dedup();
        changed
    }

    fn listed_before(&self, top: &Path) -> (Option<String>, Listing) {
        let kept = {
            let listings = self
                .reads
                .listings
                .lock()
                .unwrap_or_else(|e| e.into_inner());
            listings.get(top).and_then(|(stamp, head, listing)| {
                (reads::listing_stamp(top, listing).as_ref() == Some(stamp))
                    .then(|| (head.clone(), listing.clone()))
            })
        };
        if let Some((head, listing)) = kept {
            return (Some(head), listing);
        }
        let head = self.commit_at(top, "HEAD");
        let listing = self.list_checkout(top);
        if let (Some(head), Some(listing)) = (&head, &listing)
            && let Some(stamp) = reads::listing_stamp(top, listing)
        {
            self.reads
                .listings
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .insert(top.to_owned(), (stamp, head.clone(), listing.clone()));
        }
        (head, listing.unwrap_or_default())
    }

    fn list_checkout(&self, top: &Path) -> Option<Listing> {
        let (_, reference) = self.default_branch(top)?;
        let base = self.run(top, &["merge-base", &reference, "HEAD"]).ok()?;
        let files = self.listed_against(top, &base, None).ok()?;
        let mut listing = Listing::new();
        for file in files {
            if let Some(from) = &file.from {
                listing.insert(top.join(from), None);
            }
            listing.insert(top.join(&file.path), file.blob);
        }
        Some(listing)
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    fn git(dir: &Path, args: &[&str]) {
        let ok = std::process::Command::new("git")
            .current_dir(dir)
            .args(["-c", "user.name=t", "-c", "user.email=t@t"])
            .args(args)
            .output()
            .unwrap()
            .status
            .success();
        assert!(ok, "git {args:?}");
    }

    fn git_spawns() -> u64 {
        rpc::busy::snapshot()
            .into_iter()
            .filter(|row| row.kind == contracts::BusyKind::Spawn && row.name.starts_with("git "))
            .map(|row| row.calls)
            .sum()
    }

    fn checkout() -> (tempfile::TempDir, PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().canonicalize().unwrap();
        git(&root, &["init", "-q", "-b", "main"]);
        std::fs::write(root.join("a"), "1").unwrap();
        git(&root, &["add", "a"]);
        git(&root, &["commit", "-q", "-m", "one"]);
        git(&root, &["switch", "-q", "-c", "work"]);
        (dir, root)
    }

    #[test]
    fn dl11566c_a_hundred_signals_over_an_unchanged_worktree_start_one_git_per_kind() {
        let (_dir, root) = checkout();
        let git = Git::with_path(std::env::var_os("PATH").unwrap());
        let first = git.list_before(&root, &[]);
        let after_first = git_spawns();
        assert!(after_first > 0);
        for _ in 0..99 {
            let again = git.list_before(&root, &[]);
            assert_eq!(again.starts, first.starts);
        }
        assert_eq!(git_spawns(), after_first);
    }

    #[test]
    fn dl11566c_a_head_move_reads_git_again_once() {
        let (_dir, root) = checkout();
        let git = Git::with_path(std::env::var_os("PATH").unwrap());
        let first = git.list_before(&root, &[]);
        std::fs::write(root.join("b"), "2").unwrap();
        self::git(&root, &["add", "b"]);
        self::git(&root, &["commit", "-q", "-m", "two"]);
        let before = git_spawns();
        let moved = git.list_before(&root, &[]);
        assert_ne!(moved.starts, first.starts);
        let read = git_spawns();
        assert!(read > before);
        git.list_before(&root, &[]);
        assert_eq!(git_spawns(), read);
    }
}
