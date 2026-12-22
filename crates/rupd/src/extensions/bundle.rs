//! HU29: the Extensions that come with roundup load beside the owner's own.

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::{Host, manifest};
use std::path::Path;

impl Host {
    /// Also loads the Extensions in `folder`, which take a name over the owner's own, and runs
    /// each with `node` when given (the App's sidecar node) instead of the one on `PATH`.
    pub(crate) fn bundle(&mut self, folder: PathBuf, node: Option<PathBuf>) {
        self.bundled = Some(folder);
        if let Some(node) = node {
            self.node = node.into_os_string();
        }
    }

    pub(super) fn ships(&self, name: &str) -> bool {
        let root = self.bundled.as_ref();
        root.is_some_and(|root| manifest::fingerprint(&root.join(name)).is_some())
    }

    /// Each Extension folder to load, by name, with what changes when it is saved.
    pub(super) fn discover(&self) -> BTreeMap<String, (PathBuf, String)> {
        let mut folders = BTreeMap::new();
        for root in self.bundled.iter().chain([&self.dir]) {
            for entry in std::fs::read_dir(root).into_iter().flatten().flatten() {
                let folder = entry.path();
                let name = entry.file_name().to_string_lossy().into_owned();
                if !name.starts_with('.')
                    && let Some(print) = manifest::fingerprint(&folder)
                {
                    folders.entry(name).or_insert((folder, print));
                }
            }
        }
        folders
    }

    /// OC8711e: `discover` for the folders `names` only; it reads no other.
    pub(super) fn discover_named(
        &self,
        names: &BTreeSet<String>,
    ) -> BTreeMap<String, (PathBuf, String)> {
        let mut folders = BTreeMap::new();
        for name in names {
            for root in self.bundled.iter().chain([&self.dir]) {
                let folder = root.join(name);
                if let Some(print) = manifest::fingerprint(&folder) {
                    folders.insert(name.clone(), (folder, print));
                    break;
                }
            }
        }
        folders
    }
}

/// OC8711e: the Extensions a file event touches, by folder name under `dir`; a path outside every
/// Extension folder, or the folder itself, touches none. It reads nothing.
pub fn touched(dir: &Path, paths: &[PathBuf]) -> BTreeSet<String> {
    paths
        .iter()
        .filter_map(|path| path.strip_prefix(dir).ok()?.components().next())
        .map(|first| first.as_os_str().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect()
}
