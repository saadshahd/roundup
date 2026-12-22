#![deny(clippy::fn_params_excessive_bools)]

use super::*;
use crate::id::AgentId;

pub(in crate::claude_code) struct Paths {
    pub agents: PathBuf,
    pub settings: PathBuf,
    pub mcp_config: PathBuf,
    pub brief: PathBuf,
    pub extras: PathBuf,
    pub plugins: PathBuf,
}

impl Paths {
    pub fn new(dir: &Path, id: AgentId) -> Self {
        Self {
            agents: agents_dir(dir),
            settings: settings_path(dir, id),
            mcp_config: mcp_config_path(dir, id),
            brief: brief_path(dir, id),
            extras: extras_dir(dir, id),
            plugins: agents_dir(dir).join(format!("{id}.plugins")),
        }
    }
}

pub(in crate::claude_code) fn agents_dir(dir: &Path) -> PathBuf {
    dir.join("agents")
}

pub(in crate::claude_code) fn settings_path(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.settings.json"))
}

pub(in crate::claude_code) fn mcp_config_path(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.mcp.json"))
}

pub fn settings_marker(dir: &Path, id: &str) -> Option<PathBuf> {
    let dir = dir.canonicalize().ok()?;
    Some(settings_path(&dir, AgentId::parse(id)?))
}

pub(in crate::claude_code) fn lean_path(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.lean.json"))
}

pub(in crate::claude_code) fn start_settings_path(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.start.json"))
}

pub(in crate::claude_code) fn extra_dirs_path(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.dirs.json"))
}

pub(in crate::claude_code) fn extras_dir(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.extras"))
}

pub(in crate::claude_code) fn lean_of(role: Role, pair: &LaunchFacts) -> Option<Lean> {
    match (role, &pair.lean) {
        (_, Some(lean)) => Some(lean.clone()),
        (Role::Door, None) => Some(Lean::default()),
        _ => None,
    }
}

pub(in crate::claude_code) fn brief_path(dir: &Path, id: AgentId) -> PathBuf {
    agents_dir(dir).join(format!("{id}.brief.md"))
}

pub(in crate::claude_code) fn enabled_plugin<'a>(
    settings: &'a Value,
    name: &str,
) -> Option<&'a str> {
    settings
        .get("enabledPlugins")?
        .as_object()?
        .iter()
        .find(|(key, value)| key.split('@').next() == Some(name) && value.as_bool() == Some(true))
        .map(|(key, _)| key.as_str())
}
