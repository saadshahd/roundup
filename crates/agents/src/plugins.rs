use std::collections::{BTreeMap, BTreeSet};
use std::fmt;
use std::io::Read;
use std::os::unix::fs::PermissionsExt;
use std::path::{Component, Path, PathBuf};

use base64::Engine;
use serde::{Deserialize, Deserializer, de::Error as _};
use sha2::{Digest, Sha256};

const REPOSITORY: &str = "https://github.com/saadshahd/moo.md";
const PACKED: &[u8] = include_bytes!("../assets/plugins/moo.json.gz");
const CHECKSUM: &str = include_str!("../assets/plugins/moo.sha256");

include!("../assets/plugins/pin.rs");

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
    #[serde(deserialize_with = "content_bytes")]
    pub(crate) content: Vec<u8>,
}

fn content_bytes<'de, D: Deserializer<'de>>(deserializer: D) -> Result<Vec<u8>, D::Error> {
    #[derive(Deserialize)]
    #[serde(untagged)]
    enum Content {
        Text(String),
        Binary { base64: String },
    }
    match Content::deserialize(deserializer)? {
        Content::Text(text) => Ok(text.into_bytes()),
        Content::Binary { base64 } => base64::engine::general_purpose::STANDARD
            .decode(base64)
            .map_err(D::Error::custom),
    }
}

#[derive(Deserialize)]
struct Manifest {
    name: String,
    version: String,
}

impl Source {
    pub(crate) fn verify_manifests(&self, manifest_rel: &str) -> Result<(), Error> {
        for (name, version) in PLUGINS {
            let path = format!("{name}/{manifest_rel}");
            let asset = self
                .assets
                .iter()
                .find(|a| a.path == path)
                .ok_or_else(|| Error::Integrity(path.clone()))?;
            let manifest: Manifest = serde_json::from_slice(&asset.content)
                .map_err(|_| Error::Integrity(path.clone()))?;
            if manifest.name != name || manifest.version != version {
                return Err(Error::Integrity(path));
            }
        }
        Ok(())
    }
}

fn unpack(packed: &[u8]) -> Result<Source, Error> {
    let mut bytes = Vec::new();
    flate2::read::GzDecoder::new(packed).read_to_end(&mut bytes)?;
    serde_json::from_slice(&bytes).map_err(|e| Error::Integrity(e.to_string()))
}

pub(crate) fn source() -> Result<Source, Error> {
    if checksum(PACKED) != CHECKSUM.trim() {
        return Err(Error::Integrity("embedded moo.json.gz".into()));
    }
    let source = unpack(PACKED)?;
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
            || checksum(&asset.content) != asset.sha256
        {
            return Err(Error::Integrity(asset.path.clone()));
        }
    }
    Ok(source)
}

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
        .map(|asset| (PathBuf::from(asset.path), asset.content))
        .collect())
}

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

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;

    #[test]
    fn q13_a_picture_in_a_plugin_is_packed_and_delivered_byte_for_byte() {
        const PICTURE: &[u8] = b"\x89PNG\r\n\x1a\n\0\xff";
        let run =
            |command: &mut std::process::Command| assert!(command.status().unwrap().success());
        let repo = tempfile::tempdir().unwrap();
        for (name, version) in PLUGINS {
            let folder = repo.path().join(name).join(".claude-plugin");
            std::fs::create_dir_all(&folder).unwrap();
            std::fs::write(
                folder.join("plugin.json"),
                format!(r#"{{"name":"{name}","version":"{version}"}}"#),
            )
            .unwrap();
            std::fs::write(folder.join("icon.png"), PICTURE).unwrap();
        }
        for args in [
            &["init", "--quiet"][..],
            &["add", "."],
            &["commit", "--quiet", "-m", "plugins"],
        ] {
            run(std::process::Command::new("git")
                .arg("-C")
                .arg(repo.path())
                .args(["-c", "user.name=t", "-c", "user.email=t@example.invalid"])
                .args(["-c", "commit.gpgsign=false"])
                .args(args));
        }
        let out = tempfile::tempdir().unwrap();
        run(std::process::Command::new("python3")
            .arg(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/assets/plugins/pack.py"
            ))
            .arg("--source")
            .arg(repo.path())
            .arg("--out")
            .arg(out.path()));

        let source = unpack(&std::fs::read(out.path().join("moo.json.gz")).unwrap()).unwrap();
        let delivered = tempfile::tempdir().unwrap();
        write_and_validate(delivered.path(), &source.assets).unwrap();
        assert_eq!(
            std::fs::read(delivered.path().join("hope/.claude-plugin/icon.png")).unwrap(),
            PICTURE
        );
    }
}
