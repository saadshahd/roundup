use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use super::Git;
use super::landed::checkout_of;

pub type Listing = BTreeMap<PathBuf, Option<String>>;

#[derive(Default)]
pub struct Before {
    pub(super) listing: Listing,
    pub(super) marks: std::collections::BTreeMap<PathBuf, super::change_writes::Mark>,
    pub starts: Vec<(PathBuf, String)>,
}

impl Git {
    pub fn list_before(&self, start: &Path, edits: &[String]) -> Before {
        let mut tops = self.written_tops(edits);
        if let Some(top) = checkout_of(start)
            && !tops.contains(&top)
        {
            tops.push(top);
        }
        let mut before = Before::default();
        for top in tops {
            let Ok((head, base)) = self.head_and_base(&top) else {
                before
                    .starts
                    .extend(self.commit_at(&top, "HEAD").map(|head| (top, head)));
                continue;
            };
            let stamp = self.listing_stamp(&top, &base);
            let listing = stamp
                .and_then(|stamp| self.kept_listing(&top, &stamp))
                .or_else(|| self.list_checkout(&top, &base));
            before.starts.push((top, head));
            before.listing.extend(listing.unwrap_or_default());
        }
        before
    }

    pub fn changed_since(&self, before: &Before) -> Vec<String> {
        let mut listed: Vec<&Path> = Vec::new();
        let mut now = Listing::new();
        for (top, _) in &before.starts {
            if let Ok((_, base)) = self.head_and_base(top)
                && let Some(listing) = self.list_checkout(top, &base)
            {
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

    fn list_checkout(&self, top: &Path, base: &str) -> Option<Listing> {
        let stamp = self.listing_stamp(top, base);
        let files = self.list_paths_and_blobs(top, base).ok()?;
        let mut listing = Listing::new();
        for (path, from, blob) in files {
            if let Some(from) = from {
                listing.insert(top.join(from), None);
            }
            listing.insert(top.join(path), blob);
        }
        if let Some(stamp) = stamp {
            self.keep_listing(top, stamp, &listing);
        }
        Some(listing)
    }
}
