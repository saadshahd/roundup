use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use contracts::agent::Extras;
use rpc::{RpcError, code};
use serde_json::{Map, Value};

pub struct Sources<'a> {
    pub claude_dir: &'a Path,
    pub claude_json: &'a Path,
    pub project: &'a Path,
}

#[derive(Default)]
pub struct Delivery {
    pub skills: Vec<(String, PathBuf)>,
    pub plugins: Vec<PathBuf>,
    pub servers: Map<String, Value>,
    pub computer_use: bool,
}

pub const COMPUTER_USE: &str = "computer-use";
pub const COMPUTER_USE_SWITCH: &str = "--computer-use-mcp";

const SHIPPED_SKILLS: [&str; 14] = [
    "claude-api",
    "code-review",
    "dataviz",
    "fewer-permission-prompts",
    "init",
    "keybindings-help",
    "loop",
    "plugin-authoring",
    "run",
    "schedule",
    "security-review",
    "simplify",
    "update-config",
    "workflow-authoring",
];

fn read_json(path: &Path) -> Option<Value> {
    serde_json::from_slice(&std::fs::read(path).ok()?).ok()
}

fn skill_folders(root: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(root) else {
        return Vec::new();
    };
    entries
        .filter_map(Result::ok)
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| Some((entry.file_name().into_string().ok()?, entry.path())))
        .collect()
}

fn skills(src: &Sources<'_>) -> Vec<(String, PathBuf)> {
    let mut found = skill_folders(&src.project.join(".claude/skills"));
    for (name, path) in skill_folders(&src.claude_dir.join("skills")) {
        if !found.iter().any(|(taken, _)| *taken == name) {
            found.push((name, path));
        }
    }
    found
}

fn plugins(src: &Sources<'_>) -> Vec<(String, PathBuf)> {
    let installed = read_json(&src.claude_dir.join("plugins/installed_plugins.json"));
    let Some(Value::Object(plugins)) = installed.as_ref().and_then(|v| v.get("plugins")) else {
        return Vec::new();
    };
    plugins
        .iter()
        .filter_map(|(key, installs)| {
            let path = installs.get(0)?.get("installPath")?.as_str()?;
            Some((key.clone(), PathBuf::from(path)))
        })
        .collect()
}

fn plugin_skills(src: &Sources<'_>) -> Vec<(String, PathBuf)> {
    plugins(src)
        .into_iter()
        .flat_map(|(key, install)| {
            let plugin = key.split('@').next().unwrap_or(&key).to_owned();
            let mut found = skill_folders(&install.join("skills"));
            found.extend(manifest_skills(&install));
            found
                .into_iter()
                .map(move |(skill, _)| (format!("{plugin}:{skill}"), install.clone()))
        })
        .collect()
}

fn manifest_skills(install: &Path) -> Vec<(String, PathBuf)> {
    let Some(Value::Array(listed)) = read_json(&install.join(".claude-plugin/plugin.json"))
        .and_then(|v| v.get("skills").cloned())
    else {
        return Vec::new();
    };
    let Ok(root) = install.canonicalize() else {
        return Vec::new();
    };
    listed
        .iter()
        .filter_map(Value::as_str)
        .filter_map(|relative| {
            let folder = install.join(relative).canonicalize().ok()?;
            if !folder.starts_with(&root) || !folder.join("SKILL.md").is_file() {
                return None;
            }
            Some((folder.file_name()?.to_str()?.to_owned(), folder))
        })
        .collect()
}

fn servers(src: &Sources<'_>) -> Map<String, Value> {
    let mut found = Map::new();
    let config = read_json(src.claude_json);
    let project = config.as_ref().and_then(|config| {
        let key = src.project.to_string_lossy();
        config.get("projects")?.get(key.as_ref())
    });
    let file = read_json(&src.project.join(".mcp.json"));
    for from in [file.as_ref(), project, config.as_ref()]
        .into_iter()
        .flatten()
    {
        if let Some(Value::Object(map)) = from.get("mcpServers") {
            for (name, server) in map {
                found.entry(name.clone()).or_insert_with(|| server.clone());
            }
        }
    }
    found.remove("roundup");
    found.remove(COMPUTER_USE);
    found
}

pub fn available(src: &Sources<'_>) -> Extras {
    let named = |mut names: Vec<String>| {
        names.sort();
        names
    };
    Extras {
        skills: named(
            skills(src)
                .into_iter()
                .chain(plugin_skills(src))
                .map(|(name, _)| name)
                .chain(SHIPPED_SKILLS.map(str::to_owned))
                .collect::<BTreeSet<_>>()
                .into_iter()
                .collect(),
        ),
        plugins: named(plugins(src).into_iter().map(|(key, _)| key).collect()),
        mcp: named(
            servers(src)
                .into_iter()
                .map(|(name, _)| name)
                .chain([COMPUTER_USE.to_owned()])
                .collect(),
        ),
    }
}

pub fn resolve(src: &Sources<'_>, extras: &Extras) -> Result<Delivery, RpcError> {
    let mut delivery = Delivery::default();
    let mut unknown = Vec::new();
    let known_skills = if extras.skills.is_empty() {
        Vec::new()
    } else {
        skills(src)
    };
    let known_plugin_skills = if extras.skills.iter().any(|name| name.contains(':')) {
        plugin_skills(src)
    } else {
        Vec::new()
    };
    let known_plugins = if extras.plugins.is_empty() {
        Vec::new()
    } else {
        plugins(src)
    };
    let known_servers = if extras.mcp.is_empty() {
        Map::new()
    } else {
        servers(src)
    };
    for name in &extras.skills {
        if let Some(found) = known_skills.iter().find(|(known, _)| known == name) {
            delivery.skills.push(found.clone());
        } else if let Some((_, install)) =
            known_plugin_skills.iter().find(|(known, _)| known == name)
        {
            if !delivery.plugins.contains(install) {
                delivery.plugins.push(install.clone());
            }
        } else if !SHIPPED_SKILLS.contains(&name.as_str()) {
            unknown.push(format!("skill {name}"));
        }
    }
    for name in &extras.plugins {
        let found = known_plugins
            .iter()
            .find(|(key, _)| key == name || key.split('@').next() == Some(name));
        match found {
            Some((_, path)) => {
                if !delivery.plugins.contains(path) {
                    delivery.plugins.push(path.clone());
                }
            }
            None => unknown.push(format!("plugin {name}")),
        }
    }
    for name in &extras.mcp {
        if name == COMPUTER_USE {
            delivery.computer_use = true;
            continue;
        }
        match known_servers.get(name) {
            Some(server) => {
                delivery.servers.insert(name.clone(), server.clone());
            }
            None => unknown.push(format!("mcp server {name}")),
        }
    }
    if unknown.is_empty() {
        Ok(delivery)
    } else {
        Err(RpcError::new(
            code::INVALID_PARAMS,
            format!(
                "unknown extras, nothing started: {}; read `agent_extras` for the names",
                unknown.join(", ")
            ),
        ))
    }
}

pub fn merged(a: &Extras, b: &Extras) -> Extras {
    let join = |a: &[String], b: &[String]| {
        let mut all = a.to_vec();
        all.extend(b.iter().filter(|name| !a.contains(name)).cloned());
        all
    };
    Extras {
        skills: join(&a.skills, &b.skills),
        plugins: join(&a.plugins, &b.plugins),
        mcp: join(&a.mcp, &b.mcp),
    }
}

pub(super) fn skill_plugin(
    folder: &Path,
    skills: &[(String, PathBuf)],
) -> Result<PathBuf, RpcError> {
    if super::launch_files::is_symlink(folder) {
        return Err(RpcError::internal(format!(
            "{} is a symlink",
            folder.display()
        )));
    }
    match std::fs::remove_dir_all(folder) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => {
            return Err(RpcError::internal(err));
        }
        _ => {}
    }
    super::launch_files::replace_text(
        &folder.join(".claude-plugin/plugin.json"),
        r#"{"name":"roundup-extras","version":"0.0.1"}"#,
    )
    .map_err(RpcError::internal)?;
    std::fs::create_dir_all(folder.join("skills")).map_err(RpcError::internal)?;
    for (name, source) in skills {
        std::os::unix::fs::symlink(source, folder.join("skills").join(name))
            .map_err(RpcError::internal)?;
    }
    Ok(folder.to_owned())
}
