//! OSW1, OSW2: the files a shell or REPL call changed, read as the difference between two listings
//! of the checkouts it can reach, taken at its `PreToolUse` and its `PostToolUse`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Git;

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
        if let Some(top) = self
            .run(start, &["rev-parse", "--show-toplevel"])
            .ok()
            .and_then(|top| std::fs::canonicalize(top).ok())
            && !tops.contains(&top)
        {
            tops.push(top);
        }
        let mut before = Before::default();
        for top in tops {
            if let Some(head) = self.commit_at(&top, "HEAD") {
                before.starts.push((top.clone(), head));
            }
            before.listing.extend(self.list_checkout(&top));
        }
        before
    }

    /// The absolute paths whose listing differs between `before` and now, in the checkouts `before`
    /// was taken of.
    pub fn changed_since(&self, before: &Before) -> Vec<String> {
        let now: Listing = before
            .starts
            .iter()
            .flat_map(|(top, _)| self.list_checkout(top))
            .collect();
        let mut changed: Vec<String> = before
            .listing
            .keys()
            .chain(now.keys())
            .filter(|path| before.listing.get(*path) != now.get(*path))
            .map(|path| path.display().to_string())
            .collect();
        changed.sort();
        changed.dedup();
        changed
    }

    fn list_checkout(&self, top: &Path) -> Listing {
        let git = self.bounded();
        let Some((_, reference)) = git.default_branch(top) else {
            return Listing::new();
        };
        let Ok(base) = git.run(top, &["merge-base", &reference, "HEAD"]) else {
            return Listing::new();
        };
        let Ok(files) = git.listed_against(top, &base, None) else {
            return Listing::new();
        };
        let mut listing = Listing::new();
        for file in files {
            if let Some(from) = &file.from {
                listing.insert(top.join(from), None);
            }
            listing.insert(top.join(&file.path), file.blob);
        }
        listing
    }
}
