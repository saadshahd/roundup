//! Q11: Claude Code delivery of the shared moo.md plugin bundle (`crate::plugins`) plus roundup's
//! own `/handoff` command, delivered only beneath roundup's data directory.
//! The caller supplies Project data, never the Project working directory. No network or user
//! configuration is read. Keep the returned bundle alive for the lifetime of its Agent.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::plugins::{self as bundle, Asset, PLUGINS, Source};
use rpc::busy::AsyncCommand as Command;

const MANIFEST: &str = ".claude-plugin/plugin.json";
const PROBE: &str = include_str!("../../assets/plugins/runtime.test.ts.in");
/// H7200f: roundup's own plugin, one command beside the pinned ones; its files are not in `PACKED`.
const OWN: [(&str, &str); 2] = [
    (
        "roundup/.claude-plugin/plugin.json",
        include_str!("../../assets/plugins/roundup/plugin.json"),
    ),
    (
        "roundup/commands/handoff.md",
        include_str!("../../assets/plugins/roundup/handoff.md"),
    ),
];

#[derive(Debug)]
pub enum Error {
    Integrity(String),
    Storage(std::io::Error),
    UnsupportedRuntime(String),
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
            Self::UnsupportedRuntime(detail) => write!(
                f,
                "Q11 unsupported Claude runtime: {detail}; use a Claude release supporting function hooks, claude-code.update and plugin test (verified with 2.1.296); keep CLAUDE_CODE_ENABLE_FUNCTION_HOOKS=1"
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

impl From<bundle::Error> for Error {
    fn from(error: bundle::Error) -> Self {
        match error {
            bundle::Error::Integrity(path) => Self::Integrity(path),
            bundle::Error::Storage(err) => Self::Storage(err),
        }
    }
}

/// Complete materialized plugin set. Its private staging directory is deleted on drop.
/// Every asset is checked before publication; callers cannot receive a partial set.
pub struct Plugins {
    storage: tempfile::TempDir,
    directories: [PathBuf; 8],
    source: Source,
}

/// Materialize all pinned bytes offline. `data` must be roundup-owned Project data.
/// Unique staging avoids concurrent delivery races and never overwrites an existing directory.
pub fn materialize(data: &Path) -> Result<Plugins, Error> {
    let mut source = bundle::source()?;
    source.verify_manifests(MANIFEST)?;
    source.assets.extend(OWN.map(|(path, content)| Asset {
        path: path.into(),
        mode: 0o644,
        sha256: bundle::checksum(content.as_bytes()),
        content: content.into(),
    }));
    std::fs::create_dir_all(data)?;
    let storage = tempfile::Builder::new()
        .prefix("q11-plugins-")
        .tempdir_in(data)?;
    bundle::write_and_validate(storage.path(), &source.assets)?;
    let [hope, hunch, hold, sound, structure, craft, design] =
        PLUGINS.map(|(name, _)| storage.path().join(name));
    let directories = [
        hope,
        hunch,
        hold,
        sound,
        structure,
        craft,
        design,
        storage.path().join("roundup"),
    ];
    Ok(Plugins {
        storage,
        directories,
        source,
    })
}

impl Plugins {
    pub fn directories(&self) -> &[PathBuf; 8] {
        &self.directories
    }

    /// Check every pinned file and its mode again immediately before configuring a launch.
    /// A symlink, absent file, changed byte or extra file rejects the whole set.
    pub fn validate(&self) -> Result<(), Error> {
        bundle::validate_tree(self.storage.path(), &self.source.assets).map_err(Into::into)
    }

    /// Exercise the actual Claude module loader, including the vendor `update` import,
    /// hunch's local modules and both registration functions, without a model request/login.
    /// Run when selecting a runtime, outside the cold Agent-start path. Retain the returned
    /// runtime for launches; changing the executable requires another probe.
    pub async fn runtime(&self, executable: &Path) -> Result<Runtime, Error> {
        self.validate()?;
        let probe = tempfile::Builder::new().prefix("q11-runtime-").tempdir_in(
            self.storage
                .path()
                .parent()
                .ok_or_else(|| Error::Integrity("data directory".into()))?,
        )?;
        // Claude only imports relative modules inside its plugin root. Probe byte-identical
        // copies under a separate roundup root so pinned directories gain no test files.
        for asset in self
            .source
            .assets
            .iter()
            .filter(|a| !a.path.contains(".test."))
        {
            let path = probe.path().join(&asset.path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, &asset.content)?;
        }
        std::fs::create_dir(probe.path().join("hooks"))?;
        std::fs::create_dir(probe.path().join(".claude-plugin"))?;
        std::fs::write(
            probe.path().join(".claude-plugin/plugin.json"),
            r#"{"name":"roundup-q11-probe","version":"1.0.0"}"#,
        )?;
        std::fs::write(
            probe.path().join("hooks/hooks.json"),
            r#"{"modules":["./q11.ts"]}"#,
        )?;
        std::fs::write(
            probe.path().join("hooks/q11.ts"),
            "import {register as hope} from '../hope/hooks/index.tsx';\nimport {register as hunch} from '../hunch/hooks/index.tsx';\nexport const register = (on) => { hope(on); hunch(on); };\n",
        )?;
        std::fs::write(probe.path().join("hooks/q11.test.ts"), PROBE)?;
        let executable = executable
            .canonicalize()
            .map_err(|e| Error::UnsupportedRuntime(e.to_string()))?;
        let mut command = rpc::busy::async_command(&executable);
        command
            .args(["plugin", "test"])
            .arg(probe.path())
            .current_dir(probe.path())
            .env("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS", "1")
            .env("CLAUDE_CONFIG_DIR", probe.path().join("config"))
            .kill_on_drop(true);
        let output = tokio::time::timeout(Duration::from_secs(15), command.output())
            .await
            .map_err(|_| {
                Error::UnsupportedRuntime("hook loader probe timed out after 15 seconds".into())
            })?
            .map_err(|e| Error::UnsupportedRuntime(e.to_string()))?;
        let report = format!(
            "{}{}",
            String::from_utf8_lossy(&output.stdout),
            String::from_utf8_lossy(&output.stderr)
        );
        if !output.status.success()
            || !report.contains("Q11 runtime hook closure")
            || !report.contains("1 pass")
        {
            return Err(Error::UnsupportedRuntime(
                report.chars().take(2000).collect(),
            ));
        }
        Ok(Runtime { executable })
    }
}

/// A Claude executable whose actual hook loader successfully imported the packaged modules.
/// It is a capability, not a version guess. #1521 owns caching it per selected executable.
pub struct Runtime {
    executable: PathBuf,
}

impl Runtime {
    /// Create a launch command only after verifying the complete set. All pinned plugin paths
    /// and the function-hook flag are inseparable; the caller adds its Agent-specific args.
    pub fn command(&self, plugins: &Plugins) -> Result<Command, Error> {
        plugins.validate()?;
        let mut command = rpc::busy::async_command(&self.executable);
        command.env("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS", "1");
        // Directory-development mode writes unpinned types/tsconfig into plugin roots,
        // poisoning exact inventory checks on subsequent launch, resume and clear.
        command.env("CLAUDE_CODE_PLUGIN_DIR_WATCH", "0");
        for path in plugins.directories() {
            command.arg("--plugin-dir").arg(path);
        }
        Ok(command)
    }
}

/// LC14: whether the pinned bundle holds the `hope` skill the Door's Brief names.
pub fn has_intent() -> bool {
    bundle::has_intent()
}

/// The files of the pinned plugins `names` as `(path under the bundle, bytes)`, for a Machine
/// that cannot read this Mac's disk.
pub fn files(names: &[&str]) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    bundle::files(MANIFEST, names, &OWN).map_err(Into::into)
}
