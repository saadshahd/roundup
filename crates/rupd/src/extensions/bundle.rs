use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use super::{Host, manifest};
use std::path::Path;

impl Host {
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

pub fn touched(dir: &Path, paths: &[PathBuf]) -> BTreeSet<String> {
    paths
        .iter()
        .filter_map(|path| path.strip_prefix(dir).ok()?.components().next())
        .map(|first| first.as_os_str().to_string_lossy().into_owned())
        .filter(|name| !name.starts_with('.'))
        .collect()
}
