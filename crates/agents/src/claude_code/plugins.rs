//! Reads no network or user configuration; keep the bundle alive as long as its Agent.

use std::fmt;
use std::path::{Path, PathBuf};
use std::time::Duration;

use crate::plugins::{self as bundle, Asset, PLUGINS, Source};
use rpc::busy::AsyncCommand as Command;

const MANIFEST: &str = ".claude-plugin/plugin.json";
const PROBE: &str = include_str!("../../assets/plugins/runtime.test.ts.in");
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

pub struct Plugins {
    storage: tempfile::TempDir,
    directories: [PathBuf; 8],
    source: Source,
}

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

    pub fn validate(&self) -> Result<(), Error> {
        bundle::validate_tree(self.storage.path(), &self.source.assets).map_err(Into::into)
    }

    /// Run outside the cold Agent-start path; a changed executable needs a new probe.
    pub async fn runtime(&self, executable: &Path) -> Result<Runtime, Error> {
        self.validate()?;
        let probe = tempfile::Builder::new().prefix("q11-runtime-").tempdir_in(
            self.storage
                .path()
                .parent()
                .ok_or_else(|| Error::Integrity("data directory".into()))?,
        )?;
        // Claude imports relative modules only inside the plugin root; probing copies keeps the
        // pinned folders clean.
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

pub struct Runtime {
    executable: PathBuf,
}

impl Runtime {
    pub fn command(&self, plugins: &Plugins) -> Result<Command, Error> {
        plugins.validate()?;
        let mut command = rpc::busy::async_command(&self.executable);
        command.env("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS", "1");
        // Directory-development mode writes into plugin roots, failing the next inventory check.
        command.env("CLAUDE_CODE_PLUGIN_DIR_WATCH", "0");
        for path in plugins.directories() {
            command.arg("--plugin-dir").arg(path);
        }
        Ok(command)
    }
}

pub fn has_intent() -> bool {
    bundle::has_intent()
}

pub fn files(names: &[&str]) -> Result<Vec<(PathBuf, Vec<u8>)>, Error> {
    bundle::files(MANIFEST, names, &OWN).map_err(Into::into)
}
