//! AY2: what an Agent's agy is started with. agy reads hooks and MCP servers only from a
//! customization root (a project's `.agents/`, the user's `~/.gemini/config/`) and takes no
//! launch flag for either, nor for standing instructions (its `rules/`), so a launch carries them
//! in a workspace of roundup's own, added with `--add-dir`; the Agent's project and the user's agy
//! setup are never written.

use crate::Role;
use crate::brief;
use crate::claude_code::Permission;
use crate::guard::marks::PROJECT_DATA;
use crate::id::{AgentId, is_uuid};
use crate::launch_files::{
    discard_dir, is_symlink, path_with, replace_file, replace_text, resolve,
};
use crate::plugins::{PLUGINS, materialize_selected};
use contracts::agent::PermissionMode;
use rpc::{RpcError, code};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use shlex::try_quote;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const BIN_VARIABLE: &str = "ROUNDUP_AGY_BIN";
/// AY7: enables agy 1.5.27's OSC 7501 status reports without waiting on the startup probe,
/// unless the user already configured it in their environment (P4).
const OSC7501_VARIABLE: &str = "AGY_CLI_OSC7501";
const MANIFEST: &str = ".antigravity-plugin/plugin.json";
const USER_MANIFESTS: [&str; 5] = [
    "plugin.json",
    ".antigravity-plugin/plugin.json",
    ".gemini-plugin/plugin.json",
    ".claude-plugin/plugin.json",
    "gemini-extension.json",
];

pub(super) const CLI_FALLBACK: &str = "\n\nIf no `roundup` tools are listed, run each as a command in your shell: `agent_context` is `rup agent context`, `message_list` is `rup message list`, `agent_digest` is `rup agent digest`, `agent_spawn` is `rup agent spawn`, `todo_create` is `rup todo create`, `pad_create` is `rup pad create`, and so on for every tool; `rup help` lists them. If `rup` reports that the sandbox denied the socket, run it outside the sandbox.\n";

/// The events whose hooks move an Agent's Kind (AY3).
const EVENTS: [&str; 3] = ["SessionStart", "PreInvocation", "Stop"];

#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    /// The Project's data folder (N1), which names the launch folder so Projects' ids never meet.
    pub data: &'a Path,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    /// The opening prompt, when one is owed.
    pub prompt: Option<&'a str>,
    pub model: Option<&'a str>,
    pub chosen: bool,
    /// The Effort roundup resolved; AY5 turns it into the level of a tier's Gemini id.
    pub effort: Option<&'a str>,
    /// M2219: whether the `roundup` MCP server is configured.
    pub mcp: bool,
    pub rup: &'a Path,
    /// The saved conversation this launch continues.
    pub resume: Option<&'a str>,
    pub machine: Option<&'a str>,
    /// AY11: the permission mode this launch runs in.
    pub permission: Permission,
    pub role: Role,
    /// SD2: the folders the starter named, each a further `--add-dir` and a trusted workspace.
    pub extra_dirs: &'a [String],
}

/// `ROUNDUP_AGY_BIN`, else `agy`; a variable set to nothing counts as unset.
pub(super) fn bin(var: impl Fn(&str) -> Option<OsString>) -> OsString {
    var(BIN_VARIABLE)
        .filter(|bin| !bin.is_empty())
        .unwrap_or_else(|| "agy".into())
}

/// [`bin`] as this process's environment has it.
#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn env_bin() -> OsString {
    bin(|name| std::env::var_os(name))
}

/// The folder an Agent's launch files go in: in the temp folder, whose path sorts after any
/// Agent's cwd (see `launch`), named by its Project and id.
fn launch_dir(var: &impl Fn(&str) -> Option<OsString>, data: &Path, id: AgentId) -> PathBuf {
    let digest = Sha256::digest(data.as_os_str().as_encoded_bytes());
    let project: String = digest
        .iter()
        .take(4)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let temp = var("TMPDIR")
        .filter(|temp| !temp.is_empty())
        .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    temp.canonicalize()
        .unwrap_or(temp)
        .join(format!("roundup-agy-{project}-{id}"))
}

/// AY2: the argv and environment of one launch, after its launch files are written.
pub(crate) fn launch(
    request: &Request<'_>,
) -> Result<(Vec<String>, BTreeMap<String, String>), RpcError> {
    launch_with(|name| std::env::var_os(name), request)
}

pub(super) fn launch_with(
    var: impl Fn(&str) -> Option<OsString>,
    request: &Request<'_>,
) -> Result<(Vec<String>, BTreeMap<String, String>), RpcError> {
    let invalid = |message: String| RpcError::new(code::INVALID_PARAMS, message);
    if let Some(machine) = request.machine {
        return Err(RpcError::conflict(format!(
            "the agy Adapter cannot start on machine {machine}: its launch files and rup are this Mac's own"
        )));
    }
    if let Some(conversation) = request.resume
        && !is_uuid(conversation)
    {
        return Err(invalid(format!(
            "{conversation:?} is not a conversation id"
        )));
    }
    let id = AgentId::parse(request.id)
        .ok_or_else(|| invalid(format!("{:?} is not a node id", request.id)))?;
    let program = resolve(&bin(&var), var("PATH").as_ref(), "agy", BIN_VARIABLE)?;
    let cwd = request
        .cwd
        .canonicalize()
        .map_err(|err| invalid(format!("cwd {} is unusable: {err}", request.cwd.display())))?;
    if !cwd.is_dir() {
        return Err(invalid(format!("cwd {} is not a folder", cwd.display())));
    }
    let rup_dir = request
        .rup
        .parent()
        .filter(|dir| request.rup.is_absolute() && dir.is_absolute())
        .ok_or_else(|| {
            RpcError::internal(format!(
                "rup is not at an absolute path: {}",
                request.rup.display()
            ))
        })?;
    // agy runs the Agent in the first of its workspace folders in sorted order, and ours must
    // not be it: refuse a cwd our folder does not sort after, never run in the wrong folder.
    let dir = launch_dir(&var, request.data, id);
    if dir.as_os_str() <= cwd.as_os_str() {
        return Err(RpcError::conflict(format!(
            "agy would run in {} instead of {}: it works in the first sorted workspace folder",
            dir.display(),
            cwd.display()
        )));
    }
    let home = var("HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from);
    write_launch_files(&dir, request, id, home.as_deref())?;
    let mut trusted = vec![cwd.clone(), dir.clone()];
    trusted.extend(request.extra_dirs.iter().map(PathBuf::from));
    let mut settings = json!({ "trustedWorkspaces": trusted });
    if request.permission == Permission::Selected(PermissionMode::Default)
        && let Some(settings) = settings.as_object_mut()
    {
        settings.insert("agentMode".to_owned(), json!(""));
    }
    let mut argv = vec![
        program.to_string_lossy().into_owned(),
        "--add-dir".to_owned(),
        dir.to_string_lossy().into_owned(),
    ];
    for extra in request.extra_dirs {
        argv.extend(["--add-dir".to_owned(), extra.clone()]);
    }
    argv.extend(["--settings".to_owned(), settings.to_string()]);
    match request.permission {
        Permission::Bypass => argv.push("--dangerously-skip-permissions".to_owned()),
        Permission::Selected(PermissionMode::Auto) => argv.extend(["--mode".into(), "auto".into()]),
        Permission::Selected(PermissionMode::AcceptEdits) => {
            argv.extend(["--mode".into(), "accept-edits".into()]);
        }
        Permission::Selected(PermissionMode::Plan) => argv.extend(["--mode".into(), "plan".into()]),
        Permission::Selected(PermissionMode::Default) | Permission::Inherit => {}
    }
    if let Some(model) = request
        .model
        .and_then(|model| super::models::launch_model(model, request.effort, request.chosen))
    {
        argv.extend(["--model".to_owned(), model]);
    }
    if let Some(conversation) = request.resume {
        argv.extend(["--conversation".to_owned(), conversation.to_owned()]);
    }
    if let Some(prompt) = request.prompt {
        // `=` keeps a prompt that starts with a dash from reading as a flag.
        argv.push(format!("--prompt-interactive={prompt}"));
    }
    let mut env = BTreeMap::from([
        ("ROUNDUP_AGENT_ID".to_owned(), id.to_string()),
        ("ROUNDUP_AGENT".to_owned(), id.to_string()),
        (
            PROJECT_DATA.to_owned(),
            request.data.to_string_lossy().into_owned(),
        ),
        ("PATH".to_owned(), path_with(rup_dir, var("PATH"))),
    ]);
    if var(OSC7501_VARIABLE).is_none_or(|value| value.is_empty()) {
        env.insert(OSC7501_VARIABLE.to_owned(), "on".to_owned());
    }
    Ok((argv, env))
}

/// The Brief as an always-on rule, the hooks that report to `rup signal`, the pinned moo.md plugins that the user has not
/// installed and enabled in agy (Q11, AY6, LC5), and when the Project's MCP is on the plugin that
/// starts `rup mcp`, all in `dir`'s `.agents/` (agy's own customization root).
fn write_launch_files(
    dir: &Path,
    request: &Request<'_>,
    id: AgentId,
    home: Option<&Path>,
) -> Result<(), RpcError> {
    if is_symlink(dir) {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            format!("{} is a symlink", dir.display()),
        ));
    }
    remove(dir).map_err(RpcError::internal)?;
    let quoted = |text: &str| try_quote(text).map(|text| text.into_owned());
    let (rup, id_text, attempt) = (
        request
            .rup
            .to_str()
            .ok_or_else(|| RpcError::internal("rup path is not UTF-8"))?,
        id.to_string(),
        request.attempt,
    );
    let (rup, id_arg, attempt) = (
        quoted(rup).map_err(RpcError::internal)?,
        quoted(&id_text).map_err(RpcError::internal)?,
        quoted(attempt).map_err(RpcError::internal)?,
    );
    // The hook answers `{}`: agy reads its stdout as JSON, and a `rup signal` that fails must not
    // fail the Agent's turn.
    let handler = json!([{
        "type": "command",
        "command": format!("ROUNDUP_ATTEMPT={attempt} {rup} signal {id_arg} 2>/dev/null; echo '{{}}'"),
        "timeout": 5,
    }]);
    let mut hooks: serde_json::Map<String, Value> = EVENTS
        .iter()
        .map(|event| ((*event).to_owned(), handler.clone()))
        .collect();
    // AH4: Stop reports its Signal, then answers with the Stop hand-over (CH1). Both read the one
    // payload agy writes once to stdin, so the hook keeps it; an empty answer becomes `{}`.
    hooks.insert(
        "Stop".to_owned(),
        json!([{
            "type": "command",
            "command": format!(
                "p=$(cat); printf '%s' \"$p\" | ROUNDUP_ATTEMPT={attempt} {rup} signal {id_arg} >/dev/null 2>&1; \
                 r=$(printf '%s' \"$p\" | ROUNDUP_ATTEMPT={attempt} {rup} stop-handover {id_arg} 2>/dev/null); \
                 [ -n \"$r\" ] || r='{{}}'; printf '%s' \"$r\""
            ),
            "timeout": 5,
        }]),
    );
    let mut pre: Vec<Value> = Vec::new();
    let mut approve = format!("ROUNDUP_AGENT_ID={id_arg} {rup} agy-approve");
    if request.role == Role::Door {
        approve.push_str(" --door");
    }
    if !request.mcp {
        approve.push_str(" --no-mcp");
    }
    for extra in request.extra_dirs {
        approve.push_str(" --dir ");
        approve.push_str(&quoted(extra).map_err(RpcError::internal)?);
    }
    pre.push(json!({
        "type": "command",
        "matcher": super::approval::MATCHER,
        "command": approve,
        "timeout": 600,
    }));
    let grouped = json!({ "matcher": "*", "hooks": handler });
    pre.push(grouped.clone());
    hooks.insert("PreToolUse".to_owned(), Value::Array(pre));
    hooks.insert("PostToolUse".to_owned(), json!([grouped]));
    let root = dir.join(".agents");
    replace_file(&root.join("hooks.json"), &json!({ "roundup": hooks }))
        .map_err(RpcError::internal)?;
    // AY2: an `always_on` rule is agy's seam for standing instructions; this folder is roundup's
    // own, so the user's project and `~/.gemini` hold none of it.
    replace_text(
        &root.join("rules").join("roundup.md"),
        &format!(
            "---\ntrigger: always_on\n---\n{}{}",
            brief::text(request.role, request.mcp),
            if request.mcp { CLI_FALLBACK } else { "" }
        ),
    )
    .map_err(RpcError::internal)?;
    let mut entries: Vec<Value> = Vec::new();
    if request.mcp {
        let plugin = root.join("plugins").join("roundup");
        replace_file(
            &plugin.join("plugin.json"),
            &json!({"name": "roundup", "version": "1.0.0", "description": "roundup's Todos and Messages"}),
        )
        .map_err(RpcError::internal)?;
        replace_file(
            &plugin.join("mcp_config.json"),
            &json!({"mcpServers": {"roundup": {
                "command": request.rup,
                "args": ["mcp", id_text],
                "env": {"ROUNDUP_AGENT_ID": id_text},
            }}}),
        )
        .map_err(RpcError::internal)?;
        entries.push(json!({"path": ".agents/plugins"}));
    }
    let user_plugins = user_enabled_plugins(home);
    let bundled: Vec<&str> = PLUGINS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !user_plugins.contains(*name))
        .collect();
    if !bundled.is_empty() {
        materialize_selected(&root.join("moo"), MANIFEST, &bundled).map_err(RpcError::internal)?;
        entries.push(json!({"path": ".agents/moo", "include_only": bundled}));
    }
    if !entries.is_empty() {
        replace_file(&root.join("plugins.json"), &json!({"entries": entries}))
            .map_err(RpcError::internal)?;
    }
    Ok(())
}

/// LC5, AY6: names of plugins installed and enabled in the user's `~/.gemini/config/plugins/`.
/// Read-only: never writes under `~/.gemini`. `config.json` `plugins.<dir>.enabled` overrides a
/// manifest's `disabled` flag; absent entries default to enabled.
fn user_enabled_plugins(home: Option<&Path>) -> BTreeSet<String> {
    let Some(home) = home else {
        return BTreeSet::new();
    };
    let config_root = home.join(".gemini").join("config");
    let plugins_dir = config_root.join("plugins");
    let Ok(entries) = std::fs::read_dir(&plugins_dir) else {
        return BTreeSet::new();
    };
    let enabled_overrides = std::fs::read(config_root.join("config.json"))
        .ok()
        .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
        .and_then(|value| value.get("plugins").cloned());
    let mut enabled = BTreeSet::new();
    for entry in entries.flatten() {
        let path = entry.path();
        if !path.is_dir() {
            continue;
        }
        let Some(dir_name) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let Some(manifest) = USER_MANIFESTS
            .iter()
            .find_map(|rel| std::fs::read(path.join(rel)).ok())
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .filter(Value::is_object)
        else {
            continue;
        };
        let manifest_name = manifest
            .get("name")
            .and_then(Value::as_str)
            .map(str::to_owned);
        let config_enabled = enabled_overrides.as_ref().and_then(|map| {
            map.get(&dir_name)
                .or_else(|| manifest_name.as_deref().and_then(|name| map.get(name)))
                .and_then(|entry| entry.get("enabled"))
                .and_then(Value::as_bool)
        });
        let manifest_disabled = manifest
            .get("disabled")
            .and_then(Value::as_bool)
            .unwrap_or(false);
        if config_enabled.unwrap_or(!manifest_disabled) {
            enabled.insert(dir_name);
            if let Some(name) = manifest_name {
                enabled.insert(name);
            }
        }
    }
    enabled
}

fn remove(path: &Path) -> std::io::Result<()> {
    match std::fs::remove_dir_all(path) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}

/// Delete what `launch` wrote for Agent `id`, and nothing beside it.
pub(crate) fn discard(data: &Path, id: &str) -> std::io::Result<()> {
    discard_with(|name| std::env::var_os(name), data, id)
}

pub(super) fn discard_with(
    var: impl Fn(&str) -> Option<OsString>,
    data: &Path,
    id: &str,
) -> std::io::Result<()> {
    let Some(id) = AgentId::parse(id) else {
        return Ok(());
    };
    discard_dir(&launch_dir(&var, data, id))
}
