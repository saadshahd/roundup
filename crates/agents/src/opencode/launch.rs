//! OA2: what an Agent's OpenCode is started with: its project as the TUI's positional, the
//! opening prompt as `--prompt`, and a per-Agent config dir the vendor takes in place of the
//! user's own (no Effort, permission mode or Brief seam exists, P4).

use crate::id::AgentId;
use crate::launch_files::{is_symlink, path_with, replace_file, replace_text, resolve};
use rpc::{RpcError, code};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const BIN_VARIABLE: &str = "ROUNDUP_OPENCODE_BIN";
const CLI_CONFIG: &str = "cli.json";

/// One launch of an Agent's OpenCode.
#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    /// The Project's data folder (N1), where the config dir goes.
    pub data: &'a Path,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    /// The opening prompt, when one is owed.
    pub prompt: Option<&'a str>,
    pub model: Option<&'a str>,
    /// M2219: whether the `roundup` MCP server is configured.
    pub mcp: bool,
    pub rup: &'a Path,
    /// This launch would continue a saved conversation.
    pub resume: bool,
    pub machine: Option<&'a str>,
}

/// `ROUNDUP_OPENCODE_BIN`, else `opencode`; a variable set to nothing counts as unset.
pub(super) fn bin(var: impl Fn(&str) -> Option<OsString>) -> OsString {
    var(BIN_VARIABLE)
        .filter(|bin| !bin.is_empty())
        .unwrap_or_else(|| "opencode".into())
}

/// [`bin`] as this process's environment has it.
#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn env_bin() -> OsString {
    bin(|name| std::env::var_os(name))
}

fn agents_dir(data: &Path) -> PathBuf {
    data.join("agents")
}

fn config_dir(data: &Path, id: AgentId) -> PathBuf {
    agents_dir(data).join(format!("{id}.opencode"))
}

/// OA2: the argv and environment of one launch, after its config dir is written.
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
            "the OpenCode Adapter cannot start on machine {machine}: its config dir and rup are this Mac's own"
        )));
    }
    if request.resume {
        return Err(RpcError::conflict(
            "the OpenCode Adapter has no saved-conversation resume yet",
        ));
    }
    let id = AgentId::parse(request.id)
        .ok_or_else(|| invalid(format!("{:?} is not a node id", request.id)))?;
    let program = resolve(&bin(&var), var("PATH").as_ref(), "OpenCode", BIN_VARIABLE)?;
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
    // A13: a symlinked agents folder, or one where the config dir goes, could land a write
    // anywhere, so refuse before anything is written.
    let agents = agents_dir(request.data);
    let dir = config_dir(request.data, id);
    let plugins = dir.join("plugins");
    for path in [&agents, &dir, &plugins] {
        if is_symlink(path) {
            return Err(invalid(format!("{} is a symlink", path.display())));
        }
    }
    let rup = request
        .rup
        .to_str()
        .ok_or_else(|| RpcError::internal("rup path is not UTF-8"))?;
    let plugin = plugin_script(rup, id, request.attempt)?;
    let mut config = serde_json::Map::new();
    if let Some(model) = request.model {
        config.insert("model".into(), json!(model));
    }
    if request.mcp {
        config.insert(
            "mcp".into(),
            json!({"servers": {"roundup": {
                "type": "local",
                "command": [request.rup.to_string_lossy(), "mcp", id.to_string()],
                "enabled": true,
            }}}),
        );
    }
    std::fs::create_dir_all(&dir).map_err(RpcError::internal)?;
    replace_file(&dir.join("opencode.json"), &Value::Object(config)).map_err(RpcError::internal)?;
    replace_text(&plugins.join("roundup.js"), &plugin).map_err(RpcError::internal)?;
    carry_cli_config(&var, &dir)?;
    let mut argv = vec![
        program.to_string_lossy().into_owned(),
        cwd.to_string_lossy().into_owned(),
    ];
    if let Some(prompt) = request.prompt {
        argv.extend(["--prompt".to_owned(), prompt.to_owned()]);
    }
    // A43: the folder of `rup`, then the `PATH` this process has.
    let path = path_with(rup_dir, var("PATH"));
    let mut env = BTreeMap::from([
        (
            "OPENCODE_CONFIG_DIR".to_owned(),
            dir.to_string_lossy().into_owned(),
        ),
        ("ROUNDUP_AGENT_ID".to_owned(), id.to_string()),
        ("ROUNDUP_AGENT".to_owned(), id.to_string()),
        ("PATH".to_owned(), path),
    ]);
    // AMG7: the guard marks an Agent's processes by its Daemon's socket, set or default.
    if let Ok(socket) = rpc::socket_path() {
        env.insert(
            "RUPD_SOCKET".to_owned(),
            socket.to_string_lossy().into_owned(),
        );
    }
    Ok((argv, env))
}

/// OpenCode reads `cli.json` (its TUI's devtools bar, debug and experimental flags) only from the
/// config dir, so the per-Agent dir that replaces the user's own would drop it and the Agent's
/// TUI would differ from the one the user runs in a shell. Copy the user's file in at each
/// launch; with none, leave none behind.
fn carry_cli_config(var: &impl Fn(&str) -> Option<OsString>, dir: &Path) -> Result<(), RpcError> {
    let theirs = var("XDG_CONFIG_HOME")
        .filter(|base| !base.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            var("HOME")
                .filter(|home| !home.is_empty())
                .map(|home| PathBuf::from(home).join(".config"))
        })
        .map(|base| base.join("opencode").join(CLI_CONFIG));
    let ours = dir.join(CLI_CONFIG);
    match theirs.map(std::fs::read_to_string) {
        Some(Ok(text)) => replace_text(&ours, &text).map_err(RpcError::internal),
        Some(Err(err)) if err.kind() != std::io::ErrorKind::NotFound => Err(RpcError::internal(
            format!("OpenCode's {CLI_CONFIG} is unreadable: {err}"),
        )),
        _ => match std::fs::remove_file(&ours) {
            Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(RpcError::internal(err)),
            _ => Ok(()),
        },
    }
}

/// A9254c: zero-dependency OpenCode plugin that pipes `chat.message` to `rup signal` so the
/// Daemon names the Agent from its first prompt; swallows errors so a failed signal never blocks
/// the turn.
fn plugin_script(rup: &str, id: AgentId, attempt: &str) -> Result<String, RpcError> {
    let rup = serde_json::to_string(rup).map_err(RpcError::internal)?;
    let id = serde_json::to_string(&id.to_string()).map_err(RpcError::internal)?;
    let attempt = serde_json::to_string(attempt).map_err(RpcError::internal)?;
    Ok(format!(
        "import {{ spawnSync }} from \"node:child_process\";\n\
         \n\
         export const RoundupSignal = async () => ({{\n\
         \x20 \"chat.message\": async (input, output) => {{\n\
         \x20   try {{\n\
         \x20     spawnSync({rup}, [\"signal\", {id}], {{\n\
         \x20       input: JSON.stringify({{ type: \"chat.message\", input, output }}),\n\
         \x20       env: {{ ...process.env, ROUNDUP_ATTEMPT: {attempt} }},\n\
         \x20       stdio: [\"pipe\", \"ignore\", \"ignore\"],\n\
         \x20       timeout: 5000,\n\
         \x20     }});\n\
         \x20   }} catch {{}}\n\
         \x20 }},\n\
         }});\n"
    ))
}

/// Delete what `launch` wrote for Agent `id`, and nothing beside it.
pub(crate) fn discard(data: &Path, id: &str) -> std::io::Result<()> {
    let Some(id) = AgentId::parse(id) else {
        return Ok(());
    };
    let dir = config_dir(data, id);
    if is_symlink(&dir) {
        return std::fs::remove_file(&dir);
    }
    match std::fs::remove_dir_all(&dir) {
        Err(err) if err.kind() != std::io::ErrorKind::NotFound => Err(err),
        _ => Ok(()),
    }
}
