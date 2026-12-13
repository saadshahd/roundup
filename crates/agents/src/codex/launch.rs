//! CA2, A9254b: what an Agent's Codex is started with: `--cd <cwd>`, `-c` overrides for the Model,
//! the Effort, the Brief, the `roundup` MCP server and the `UserPromptSubmit` hook with its trust, and the opening prompt as
//! the final positional. The user's login stays in the vendor's own home: nothing is set, copied or
//! read there.

use crate::Role;
use crate::brief;
use crate::id::AgentId;
use crate::launch_files::{path_with, resolve};
use rpc::{RpcError, code};
use sha2::{Digest, Sha256};
use shlex::try_quote;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::Path;

const BIN_VARIABLE: &str = "ROUNDUP_CODEX_BIN";
const HOOK_TIMEOUT: u32 = 5;
/// Where Codex keeps the trust of the one hook a `-c` override defines (its `session_flags` layer,
/// event `user_prompt_submit`, group 0, handler 0).
const HOOK_KEY: &str = "/<session-flags>/config.toml:user_prompt_submit:0:0";

/// One launch of an Agent's Codex.
#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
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
    set(format!(
        "hooks.UserPromptSubmit=[{{hooks=[{{type=\"command\",command={},timeout={HOOK_TIMEOUT}}}]}}]",
        text(&hook_command)
    ));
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
    // AMG7: the guard marks an Agent's processes by its Daemon's socket, set or default.
    if let Some(socket) = &socket {
        env.insert(
            "RUPD_SOCKET".to_owned(),
            socket.to_string_lossy().into_owned(),
        );
    }
    Ok((argv, env))
}
