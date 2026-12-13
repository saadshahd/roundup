//! CA2, A9254b: what an Agent's Codex is started with: `--cd <cwd>`, `-c` overrides for the Model,
//! the Effort, the Brief, the `roundup` MCP server and the hooks, and the opening prompt as the
//! final positional. The hooks are `UserPromptSubmit` for naming, with its trust, and the pinned
//! moo.md plugins' own. The user's login stays in the vendor's own home: nothing is set or copied there, and the only read
//! is whether a moo plugin is installed there.

use crate::Role;
use crate::brief;
use crate::id::AgentId;
use crate::launch_files::{discard_dir, is_symlink, path_with, resolve};
use crate::plugins::materialize_selected;
use rpc::{RpcError, code};
use serde_json::Value;
use sha2::{Digest, Sha256};
use shlex::try_quote;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const BIN_VARIABLE: &str = "ROUNDUP_CODEX_BIN";
/// The pinned plugins that carry Codex hooks (`hooks/codex.json`); the rest only add skills, which
/// Codex loads from an install in its own home and no launch flag can supply.
const HOOKED: [&str; 3] = ["hope", "hunch", "hold"];
/// The marketplace name moo.md's `.agents/plugins/marketplace.json` gives its plugins.
const MARKETPLACE: &str = "moo-md";
const MANIFEST: &str = ".codex-plugin/plugin.json";
const HOOK_TIMEOUT: u32 = 5;
/// Where Codex keeps the trust of the one hook a `-c` override defines (its `session_flags` layer,
/// event `user_prompt_submit`, group 0, handler 0).
const HOOK_KEY: &str = "/<session-flags>/config.toml:user_prompt_submit:0:0";

/// One launch of an Agent's Codex.
#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    /// The Project's data folder (N1), where the plugin folder goes.
    pub data: &'a Path,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    /// The opening prompt, when one is owed.
    pub prompt: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    /// M2219: whether the `roundup` MCP server is configured.
    pub mcp: bool,
    pub role: Role,
    pub rup: &'a Path,
    /// This launch would continue a saved conversation.
    pub resume: bool,
    pub machine: Option<&'a str>,
}

/// `ROUNDUP_CODEX_BIN`, else `codex`; a variable set to nothing counts as unset.
pub(super) fn bin(var: impl Fn(&str) -> Option<OsString>) -> OsString {
    var(BIN_VARIABLE)
        .filter(|bin| !bin.is_empty())
        .unwrap_or_else(|| "codex".into())
}

/// Where an Agent's moo plugins unpack, and the folder their hooks keep state in.
fn launch_dir(data: &Path, id: AgentId) -> PathBuf {
    data.join("agents").join(format!("{id}.codex"))
}

/// The hash Codex gives the hook of `command_json` (the command as a JSON string): the SHA-256 of
/// its normalized identity as JSON with sorted keys (vendor fact: codex-cli 0.177.3,
/// `version_for_toml`).
pub(super) fn hook_hash(command_json: &str) -> String {
    let identity = format!(
        "{{\"event_name\":\"user_prompt_submit\",\"hooks\":[{{\"async\":false,\"command\":{command_json},\"timeout\":{HOOK_TIMEOUT},\"type\":\"command\"}}]}}"
    );
    format!("sha256:{:x}", Sha256::digest(identity))
}

/// CA2: the argv and environment of one launch.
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
            "the Codex Adapter cannot start on machine {machine}: its login and rup are this Mac's own"
        )));
    }
    if request.resume {
        return Err(RpcError::conflict(
            "the Codex Adapter has no saved-conversation resume yet",
        ));
    }
    let id = AgentId::parse(request.id)
        .ok_or_else(|| invalid(format!("{:?} is not a node id", request.id)))?;
    let program = resolve(&bin(&var), var("PATH").as_ref(), "Codex", BIN_VARIABLE)?;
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
    let rup_text = request
        .rup
        .to_str()
        .ok_or_else(|| RpcError::internal("rup path is not UTF-8"))?;
    let rup_quoted = try_quote(rup_text).map_err(RpcError::internal)?;
    let mut argv = vec![
        program.to_string_lossy().into_owned(),
        "--cd".to_owned(),
        cwd.to_string_lossy().into_owned(),
        // The `-c` overrides below need embedded mode (the hook reads this Agent's own env, which a
        // shared server would not carry). `--no-daemon` states it, so Codex stops warning that it
        // fell back.
        "--no-daemon".to_owned(),
    ];
    let socket = rpc::socket_path().ok();
    let mut set = |setting: String| argv.extend(["-c".to_owned(), setting]);
    // A value is TOML, and a JSON string or array of strings is one.
    let text = |value: &str| serde_json::to_string(value).unwrap_or_default();
    if let Some(model) = request.model {
        set(format!("model={model}"));
    }
    if let Some(effort) = request.effort {
        set(format!("model_reasoning_effort={effort}"));
    }
    if request.mcp {
        set(format!("mcp_servers.roundup.command={}", text(rup_text)));
        set(format!(
            "mcp_servers.roundup.args=[{}, {}]",
            text("mcp"),
            text(&id.to_string())
        ));
        // Codex starts an MCP server with a filtered environment, so `rup mcp` would dial the
        // default socket. Hand it this Daemon's.
        if let Some(socket) = &socket {
            set(format!(
                "mcp_servers.roundup.env={{RUPD_SOCKET={}}}",
                text(&socket.to_string_lossy())
            ));
        }
    }
    // CA2: `developer_instructions` adds to Codex's own base instructions; `model_instructions_file`
    // would replace them. The Brief is the same text every Engine gets (E9).
    set(format!(
        "developer_instructions={}",
        text(&brief::text(request.role, request.mcp))
    ));
    // A9254b: codex-cli 0.177.3 reads `hooks.json` only from `CODEX_HOME` (which CA2 never sets)
    // or `<cwd>/.codex/` (which P4 never writes), never `--add-dir`. Passing
    // `hooks.UserPromptSubmit` via `-c` uses Codex's `session_flags` layer, which merges with the
    // user's own `hooks.json` and `config.toml` hooks without touching `~/.codex` or `<cwd>`.
    // Reading `$ROUNDUP_AGENT_ID` and `$ROUNDUP_ATTEMPT` from the environment keeps the hook
    // command identical across Agents and Attempts, and `echo '{}'` keeps a `rup signal` failure
    // from blocking the user's turn. Codex runs only a hook whose hash it finds trusted, and it
    // asks the user to review one it does not; `hooks.state` trusts this hook for this launch.
    let hook_command = format!("{rup_quoted} signal \"$ROUNDUP_AGENT_ID\"; echo '{{}}'");
    // A `-c` hook list replaces the one beside it, so every hook of an event goes in one value:
    // roundup's first, then each bundled moo plugin's.
    let (mut hooks, moo_env) = moo_hooks(&var, request, id)?;
    hooks
        .entry("UserPromptSubmit".to_owned())
        .or_default()
        .insert(
            0,
            serde_json::json!({"hooks": [{"type": "command", "command": hook_command, "timeout": HOOK_TIMEOUT}]}),
        );
    for (event, groups) in hooks {
        set(format!(
            "hooks.{event}={}",
            toml_value(&Value::Array(groups))
        ));
    }
    set(format!(
        "hooks.state={{{}={{trusted_hash={}}}}}",
        text(HOOK_KEY),
        text(&hook_hash(&text(&hook_command)))
    ));
    if let Some(prompt) = request.prompt {
        // `--` keeps a prompt that starts with a dash from reading as a flag.
        argv.extend(["--".to_owned(), prompt.to_owned()]);
    }
    let mut env = BTreeMap::from([
        ("ROUNDUP_AGENT_ID".to_owned(), id.to_string()),
        ("ROUNDUP_AGENT".to_owned(), id.to_string()),
        ("ROUNDUP_ATTEMPT".to_owned(), request.attempt.to_owned()),
        ("PATH".to_owned(), path_with(rup_dir, var("PATH"))),
    ]);
    env.extend(moo_env);
    // AMG7: the guard marks an Agent's processes by its Daemon's socket, set or default.
    if let Some(socket) = &socket {
        env.insert(
            "RUPD_SOCKET".to_owned(),
            socket.to_string_lossy().into_owned(),
        );
    }
    Ok((argv, env))
}

/// Hook groups by event, and the environment those hooks read.
type MooHooks = (BTreeMap<String, Vec<Value>>, BTreeMap<String, String>);

/// The hook groups of the pinned moo plugins the user has not installed in Codex, by event, and the
/// environment they read. A plugin installed under `$CODEX_HOME/plugins/cache/moo-md/` (read only)
/// brings its own hooks, so roundup adds none for it and they never fire twice. Codex gives a
/// plugin's hooks `PLUGIN_ROOT` and `PLUGIN_DATA`; a `-c` hook has no plugin, so its command
/// exports them from `ROUNDUP_MOO_ROOT` and `ROUNDUP_MOO_DATA`. Codex runs a hook only once the
/// user has trusted its exact text, so that text names no path of this Agent: one review covers
/// every Agent.
fn moo_hooks(
    var: &impl Fn(&str) -> Option<OsString>,
    request: &Request<'_>,
    id: AgentId,
) -> Result<MooHooks, RpcError> {
    let installed = |name: &str| {
        codex_home(var).is_some_and(|home| {
            home.join("plugins/cache")
                .join(MARKETPLACE)
                .join(name)
                .is_dir()
        })
    };
    let bundled: Vec<&str> = HOOKED.into_iter().filter(|name| !installed(name)).collect();
    let mut events: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    if bundled.is_empty() {
        return Ok((events, BTreeMap::new()));
    }
    // A13: a symlinked agents folder, or one where the launch folder goes, could land a write
    // anywhere, so refuse before anything is written.
    let dir = launch_dir(request.data, id);
    let (moo, state) = (dir.join("moo"), dir.join("data"));
    for path in [&request.data.join("agents"), &dir, &moo, &state] {
        if is_symlink(path) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("{} is a symlink", path.display()),
            ));
        }
    }
    materialize_selected(&moo, MANIFEST, &bundled).map_err(RpcError::internal)?;
    for name in &bundled {
        std::fs::create_dir_all(state.join(name)).map_err(RpcError::internal)?;
    }
    let exports = |name: &str| {
        format!(
            "export PLUGIN_ROOT=\"$ROUNDUP_MOO_ROOT/{name}\" PLUGIN_DATA=\"$ROUNDUP_MOO_DATA/{name}\" CLAUDE_PLUGIN_ROOT=\"$ROUNDUP_MOO_ROOT/{name}\" CLAUDE_PLUGIN_DATA=\"$ROUNDUP_MOO_DATA/{name}\"; "
        )
    };
    for name in bundled {
        let file =
            std::fs::read(moo.join(name).join("hooks/codex.json")).map_err(RpcError::internal)?;
        let file: Value = serde_json::from_slice(&file).map_err(RpcError::internal)?;
        let by_event = file
            .get("hooks")
            .and_then(Value::as_object)
            .ok_or_else(|| RpcError::internal(format!("{name}/hooks/codex.json has no hooks")))?;
        for (event, groups) in by_event {
            for mut group in groups.as_array().cloned().unwrap_or_default() {
                let handlers = group.get_mut("hooks").and_then(Value::as_array_mut);
                for handler in handlers.into_iter().flatten() {
                    if let Some(Value::String(command)) = handler.get_mut("command") {
                        *command = format!("{}{command}", exports(name));
                    }
                }
                events.entry(event.clone()).or_default().push(group);
            }
        }
    }
    let text = |path: &Path| {
        path.to_str()
            .map(str::to_owned)
            .ok_or_else(|| RpcError::internal("moo plugin folder path is not UTF-8"))
    };
    let env = BTreeMap::from([
        ("ROUNDUP_MOO_ROOT".to_owned(), text(&moo)?),
        ("ROUNDUP_MOO_DATA".to_owned(), text(&state)?),
    ]);
    Ok((events, env))
}

/// The home Codex reads its config and installed plugins from: `CODEX_HOME`, else `~/.codex`.
fn codex_home(var: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
    var("CODEX_HOME")
        .filter(|home| !home.is_empty())
        .map(PathBuf::from)
        .or_else(|| var("HOME").map(|home| PathBuf::from(home).join(".codex")))
}

/// `value` as a TOML inline value: a JSON string, number or boolean is one, and an object's keys
/// are bare words (every key of a hook file is).
fn toml_value(value: &Value) -> String {
    match value {
        Value::Array(items) => format!(
            "[{}]",
            items.iter().map(toml_value).collect::<Vec<_>>().join(",")
        ),
        Value::Object(fields) => format!(
            "{{{}}}",
            fields
                .iter()
                .map(|(key, value)| format!("{key}={}", toml_value(value)))
                .collect::<Vec<_>>()
                .join(",")
        ),
        scalar => scalar.to_string(),
    }
}

/// Delete what `launch` wrote for Agent `id`, and nothing beside it.
pub(crate) fn discard(data: &Path, id: &str) -> std::io::Result<()> {
    let Some(id) = AgentId::parse(id) else {
        return Ok(());
    };
    discard_dir(&launch_dir(data, id))
}
