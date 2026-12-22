//! Q11, AY6: complete, byte-preserving moo.md plugins shared by Claude Code and agy.
//! No network or user configuration is read. Every asset is verified against the pinned
//! archive before delivery.

use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use serde::Deserialize;
use sha2::{Digest, Sha256};

const PIN: &str = "98e0a759aace76531ea7efcf3a6ac8f61a806c5c";
const REPOSITORY: &str = "https://github.com/saadshahd/moo.md";
const EXPECTED_ASSETS: usize = 596;
const PACKED: &[u8] = include_bytes!("../assets/plugins/moo.json.gz");
const CHECKSUM: &str = include_str!("../assets/plugins/moo.sha256");

/// The pinned moo.md marketplace plugins and versions in this bundle.
pub const PLUGINS: [(&str, &str); 7] = [
    ("hope", "15.3.0"),
    ("hunch", "0.48.0"),
    ("hold", "5.2.0"),
    ("sound", "0.15.0"),
    ("structure", "0.2.0"),
    ("craft", "0.6.0"),
    ("design", "0.3.0"),
];

#[derive(Debug)]
pub enum Error {
    Integrity(String),
    Storage(std::io::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Integrity(path) => write!(
                f,
                "Q11 plugin asset missing or corrupt: {path}; reinstall roundup's pinned bundle"
            ),
            Self::Storage(error) => write!(
                f,
                "Q11 cannot write plugin bundle to roundup data: {error}; check data directory permissions and free space"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Storage(error)
    }
}

#[derive(Deserialize)]
pub(crate) struct Source {
    pub(crate) repository: String,
    pub(crate) commit: String,
    pub(crate) assets: Vec<Asset>,
}

#[derive(Deserialize)]
pub(crate) struct Asset {
    pub(crate) path: String,
    pub(crate) mode: u32,
    pub(crate) sha256: String,
    pub(crate) content: String,
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: String,
}

impl Source {
    /// Verify that every pinned plugin carries `manifest_rel` with its expected name and version.
    pub(crate) fn verify_manifests(&self, manifest_rel: &str) -> Result<(), Error> {
        for (name, version) in PLUGINS {
            let path = format!("{name}/{manifest_rel}");
            let asset = self
                .assets
                .iter()
                .find(|a| a.path == path)
                .ok_or_else(|| Error::Integrity(path.clone()))?;
            let manifest: Manifest =
                serde_json::from_str(&asset.content).map_err(|_| Error::Integrity(path.clone()))?;
            if manifest.name != name || manifest.version != version {
                return Err(Error::Integrity(path));
            }
        }
        Ok(())
    }
}

/// Verify and unpack the pinned moo.md archive in memory.
pub(crate) fn source() -> Result<Source, Error> {
    if checksum(PACKED) != CHECKSUM.trim() {
        return Err(Error::Integrity("embedded moo.json.gz".into()));
    }
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(PACKED).read_to_end(&mut bytes)?;
    let source: Source =
        serde_json::from_slice(&bytes).map_err(|e| Error::Integrity(e.to_string()))?;
    if source.commit != PIN
        || source.repository != REPOSITORY
        || source.assets.len() != EXPECTED_ASSETS
    {
        return Err(Error::Integrity("pinned source provenance".into()));
    }
    let mut paths = BTreeSet::new();
    for asset in &source.assets {
        if Path::new(&asset.path)
            .components()
            .any(|c| !matches!(c, Component::Normal(_)))
            || !paths.insert(&asset.path)
            || !matches!(asset.mode, 0o644 | 0o755)
            || checksum(asset.content.as_bytes()) != asset.sha256
        {
            return Err(Error::Integrity(asset.path.clone()));
        }
    }
    Ok(source)
}

/// Write `assets` under `root` with their exact modes and verify the full tree before returning.
pub(crate) fn write_and_validate(root: &Path, assets: &[Asset]) -> Result<(), Error> {
    for asset in assets {
        let path = root.join(&asset.path);
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(&path, &asset.content)?;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(asset.mode))?;
    }
    validate_tree(root, assets)
}

/// Verify that `root` holds the exact file inventory, modes and SHA-256 digests of `assets`.
/// A symlink, absent file, changed byte or extra file rejects the whole set.
pub(crate) fn validate_tree(root: &Path, assets: &[Asset]) -> Result<(), Error> {
    let mut found = BTreeSet::new();
    inventory(root, root, &mut found)?;
    let expected: BTreeSet<_> = assets.iter().map(|a| a.path.clone()).collect();
    if found != expected {
        return Err(Error::Integrity("bundle inventory".into()));
    }
    for asset in assets {
        let path = root.join(&asset.path);
        let bytes = std::fs::read(&path).map_err(|_| Error::Integrity(asset.path.clone()))?;
        let metadata = std::fs::symlink_metadata(&path)?;
        if !metadata.is_file()
            || metadata.permissions().mode() & 0o777 != asset.mode
            || checksum(&bytes) != asset.sha256
        {
            return Err(Error::Integrity(asset.path.clone()));
        }
    }
    Ok(())
}

/// Materialize the selected pinned plugins under `root`, checking each plugin's `manifest_rel`
/// and validating every written file before returning.
pub(crate) fn materialize_selected(
    root: &Path,
    manifest_rel: &str,
    names: &[&str],
) -> Result<(), Error> {
    if names.is_empty() {
        return Ok(());
    }
    let source = source()?;
    source.verify_manifests(manifest_rel)?;
    let selected: Vec<Asset> = source
        .assets
        .into_iter()
        .filter(|asset| {
            asset
                .path
                .split('/')
                .next()
                .is_some_and(|first| names.contains(&first))
        })
        .collect();
    std::fs::create_dir_all(root)?;
    write_and_validate(root, &selected)
}

/// LC14: whether the pinned bundle holds the `hope` skill the Door's Brief names.
pub fn has_intent() -> bool {
    static FOUND: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *FOUND.get_or_init(|| {
        source().is_ok_and(|source| {
            source
                .assets
                .iter()
                .any(|asset| asset.path == "hope/skills/intent/SKILL.md")
        })
    })
}

/// The files of the pinned plugins `names` as `(path under the bundle, bytes)`, with optional
/// extra adapter-owned files appended, for a Machine that cannot read this Mac's disk.
pub(crate) fn files(
    manifest_rel: &str,
    names: &[&str],
    extra: &[(&str, &str)],
) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    let mut source = source()?;
    source.verify_manifests(manifest_rel)?;
    source
        .assets
        .extend(extra.iter().map(|&(path, content)| Asset {
            path: path.into(),
            mode: 0o644,
            sha256: checksum(content.as_bytes()),
            content: content.into(),
        }));
    Ok(source
        .assets
        .into_iter()
        .filter(|asset| {
            asset
                .path
                .split('/')
                .next()
                .is_some_and(|first| names.contains(&first))
        })
        .map(|asset| (PathBuf::from(asset.path), asset.content.into_bytes()))
        .collect())
}

/// The `key: value` pairs between a leading `---` line and the next one. `None` when the block
/// never closes or a line in it is neither a pair nor a continuation. No block gives no pairs.
pub(crate) fn front_matter(text: &str) -> Option<BTreeMap<String, String>> {
    let mut lines = text.lines();
    let mut fields = BTreeMap::new();
    if lines.next().map(str::trim_end) != Some("---") {
        return Some(fields);
    }
    let mut last: Option<String> = None;
    for line in lines {
        if line.trim_end() == "---" {
            return Some(fields);
        }
        if line.trim().is_empty() {
            continue;
        }
        if line.starts_with([' ', '\t']) {
            let key = last.as_ref()?;
            let value = fields.get_mut(key)?;
            value.push(' ');
            value.push_str(line.trim());
            continue;
        }
        let (key, value) = line.split_once(':')?;
        let value = value.trim();
        let value = if matches!(value, ">" | "|" | ">-" | "|-" | ">+" | "|+") {
            ""
        } else {
            unquote(value)
        };
        last = Some(key.trim().to_owned());
        fields.insert(key.trim().to_owned(), value.to_owned());
    }
    None
}

fn unquote(value: &str) -> &str {
    for quote in ['"', '\''] {
        if let Some(inner) = value
            .strip_prefix(quote)
            .and_then(|v| v.strip_suffix(quote))
        {
            return inner;
        }
    }
    value
}

pub(crate) fn checksum(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}

fn inventory(root: &Path, directory: &Path, files: &mut BTreeSet<String>) -> Result<(), Error> {
    for entry in std::fs::read_dir(directory)? {
        let entry = entry?;
        let kind = entry.file_type()?;
        if kind.is_symlink() {
            return Err(Error::Integrity(entry.path().display().to_string()));
        }
        if kind.is_dir() {
            inventory(root, &entry.path(), files)?;
        } else if kind.is_file() {
            let path = entry.path();
            let relative = path
                .strip_prefix(root)
                .map_err(|_| Error::Integrity(path.display().to_string()))?;
            files.insert(relative.to_string_lossy().into_owned());
        } else {
            return Err(Error::Integrity(entry.path().display().to_string()));
        }
    }
    Ok(())
}
