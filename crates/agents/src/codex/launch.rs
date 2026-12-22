//! CA2, A9254b: what an Agent's Codex is started with: `--cd <cwd>`, `-c` overrides for the Model,
//! the Effort, the Brief, the `roundup` MCP server and the hooks, and the opening prompt as the
//! final positional. The hooks are `UserPromptSubmit` for naming, with its trust, and the pinned
//! moo.md plugins' own; CA9 lists those plugins' skills after the Brief. CA6: no other flag, since
//! a Codex release may lack it. The user's login stays in the vendor's own home: nothing is set or
//! copied there, and the only reads there are whether a moo plugin is installed and the configured
//! Model (CA7).

use crate::Role;
use crate::brief;
use crate::guard::marks::PROJECT_DATA;
use crate::id::AgentId;
use crate::launch_files::{discard_dir, is_symlink, path_with, resolve};
use crate::plugins::{PLUGINS, front_matter, materialize_selected};
use rpc::{RpcError, code};
use serde_json::Value;
use sha2::{Digest, Sha256};
use shlex::try_quote;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const BIN_VARIABLE: &str = "ROUNDUP_CODEX_BIN";
/// The pinned plugins that carry Codex hooks (`hooks/codex.json`); the rest only add skills.
const HOOKED: [&str; 3] = ["hope", "hunch", "hold"];
/// The marketplace name moo.md's `.agents/plugins/marketplace.json` gives its plugins.
const MARKETPLACE: &str = "moo-md";
const MANIFEST: &str = ".codex-plugin/plugin.json";
const HOOK_TIMEOUT: u32 = 5;
/// Where Codex keeps the trust of the one hook a `-c` override defines (its `session_flags` layer,
/// event `user_prompt_submit`, group 0, handler 0).
const HOOK_KEY: &str = "/<session-flags>/config.toml:user_prompt_submit:0:0";
const STOP_KEY: &str = "/<session-flags>/config.toml:stop:0:0";
const TOOL_HOOKS: [(&str, &str, &str); 2] = [
    (
        "PreToolUse",
        "pre_tool_use",
        "/<session-flags>/config.toml:pre_tool_use:0:0",
    ),
    (
        "PostToolUse",
        "post_tool_use",
        "/<session-flags>/config.toml:post_tool_use:0:0",
    ),
];

/// One launch of an Agent's Codex.
#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    /// The Project's data folder (N1), where the plugin folder goes.
    pub data: &'a Path,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    pub prompt: Option<&'a str>,
    pub model: Option<&'a str>,
    pub effort: Option<&'a str>,
    pub mcp: bool,
    pub reports: bool,
    pub role: Role,
    pub rup: &'a Path,
    /// The saved session this launch would continue.
    pub resume: Option<&'a str>,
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

pub(super) fn hook_hash(event: &str, command_json: &str) -> String {
    let identity = format!(
        "{{\"event_name\":\"{event}\",\"hooks\":[{{\"async\":false,\"command\":{command_json},\"timeout\":{HOOK_TIMEOUT},\"type\":\"command\"}}]}}"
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
    if let Some(session) = request.resume
        && !crate::id::is_uuid(session)
    {
        return Err(invalid(format!("{session:?} is not a session id")));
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
    let mut argv = vec![program.to_string_lossy().into_owned()];
    if let Some(session) = request.resume {
        argv.extend(["resume".to_owned(), session.to_owned()]);
    }
    argv.extend(["--cd".to_owned(), cwd.to_string_lossy().into_owned()]);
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
    let Moo {
        mut hooks,
        env: moo_env,
        skills,
    } = unpack_moo(&var, request, id)?;
    let mut instructions = brief::text(request.role, request.mcp, request.reports);
    if !skills.is_empty() {
        instructions = format!("{instructions}\n\n{skills}");
    }
    set(format!("developer_instructions={}", text(&instructions)));
    let hook_command = format!("{rup_quoted} signal \"$ROUNDUP_AGENT_ID\"; echo '{{}}'");
    hooks
        .entry("UserPromptSubmit".to_owned())
        .or_default()
        .insert(
            0,
            serde_json::json!({"hooks": [{"type": "command", "command": hook_command, "timeout": HOOK_TIMEOUT}]}),
        );
    for (event, _, _) in TOOL_HOOKS {
        hooks.entry(event.to_owned()).or_default().insert(
            0,
            serde_json::json!({"hooks": [{"type": "command", "command": hook_command, "timeout": HOOK_TIMEOUT}]}),
        );
    }
    let stop_command = format!("{rup_quoted} stop-handover \"$ROUNDUP_AGENT_ID\"");
    hooks.entry("Stop".to_owned()).or_default().insert(
        0,
        serde_json::json!({"hooks": [{"type": "command", "command": stop_command, "timeout": HOOK_TIMEOUT}]}),
    );
    for (event, groups) in hooks {
        set(format!(
            "hooks.{event}={}",
            toml_value(&Value::Array(groups))
        ));
    }
    let (command_json, stop_json) = (text(&hook_command), text(&stop_command));
    let trusted: Vec<String> = std::iter::once(("user_prompt_submit", HOOK_KEY, &command_json))
        .chain(
            TOOL_HOOKS
                .iter()
                .map(|(_, event, key)| (*event, *key, &command_json)),
        )
        .chain(std::iter::once(("stop", STOP_KEY, &stop_json)))
        .map(|(event, key, command)| {
            format!(
                "{}={{trusted_hash={}}}",
                text(key),
                text(&hook_hash(event, command))
            )
        })
        .collect();
    set(format!("hooks.state={{{}}}", trusted.join(",")));
    if let Some(prompt) = request.prompt {
        // `--` keeps a prompt that starts with a dash from reading as a flag.
        argv.extend(["--".to_owned(), prompt.to_owned()]);
    }
    let mut env = BTreeMap::from([
        ("ROUNDUP_AGENT_ID".to_owned(), id.to_string()),
        ("ROUNDUP_AGENT".to_owned(), id.to_string()),
        ("ROUNDUP_ATTEMPT".to_owned(), request.attempt.to_owned()),
        (
            PROJECT_DATA.to_owned(),
            request.data.to_string_lossy().into_owned(),
        ),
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

/// What the moo plugins roundup brings add to a launch: hook groups by event, the environment
/// those hooks read, and the skill list (empty when it brings none).
#[derive(Default)]
struct Moo {
    hooks: BTreeMap<String, Vec<Value>>,
    env: BTreeMap<String, String>,
    skills: String,
}

fn unpack_moo(
    var: &impl Fn(&str) -> Option<OsString>,
    request: &Request<'_>,
    id: AgentId,
) -> Result<Moo, RpcError> {
    let installed = |name: &str| {
        codex_home(var).is_some_and(|home| {
            home.join("plugins/cache")
                .join(MARKETPLACE)
                .join(name)
                .is_dir()
        })
    };
    let bundled: Vec<&str> = PLUGINS
        .iter()
        .map(|(name, _)| *name)
        .filter(|name| !installed(name))
        .collect();
    if bundled.is_empty() {
        return Ok(Moo::default());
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
    // An earlier launch may have left a plugin since installed, or an older pin's files, and the
    // unpacked tree must hold exactly the selection.
    discard_dir(&moo).map_err(RpcError::internal)?;
    materialize_selected(&moo, MANIFEST, &bundled).map_err(RpcError::internal)?;
    let exports = |name: &str| {
        format!(
            "export PLUGIN_ROOT=\"$ROUNDUP_MOO_ROOT/{name}\" PLUGIN_DATA=\"$ROUNDUP_MOO_DATA/{name}\" CLAUDE_PLUGIN_ROOT=\"$ROUNDUP_MOO_ROOT/{name}\" CLAUDE_PLUGIN_DATA=\"$ROUNDUP_MOO_DATA/{name}\"; "
        )
    };
    let mut events: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    for &name in bundled.iter().filter(|name| HOOKED.contains(name)) {
        std::fs::create_dir_all(state.join(name)).map_err(RpcError::internal)?;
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
    Ok(Moo {
        hooks: events,
        env,
        skills: skill_list(&moo, &bundled)?,
    })
}

/// CA9: the skills of the plugins `names` unpacked under `root`, for the model to read by path:
/// Codex lists a skill itself only from its own home. The wording follows Codex's own skill list,
/// so a skill here and an installed one are used alike.
pub(super) fn skill_list(root: &Path, names: &[&str]) -> Result<String, RpcError> {
    let mut list = format!(
        "## Skills\n\nA skill is a set of local instructions to follow that is stored in a `SKILL.md` \
         file. Below are skills that can be used, besides any listed elsewhere. Each entry is \
         `<plugin>:<skill>: description`, and its file is \
         `{}/<plugin>/skills/<skill>/SKILL.md`.\n\n### Available skills",
        root.display()
    );
    for plugin in names {
        let mut skills: Vec<PathBuf> = std::fs::read_dir(root.join(plugin).join("skills"))
            .map_err(RpcError::internal)?
            .map(|entry| entry.map(|entry| entry.path()))
            .collect::<std::io::Result<_>>()
            .map_err(RpcError::internal)?;
        // A `skills/` folder also holds code the skills share, which is no skill.
        skills.retain(|entry| entry.join("SKILL.md").is_file());
        skills.sort();
        for skill in skills {
            let text =
                std::fs::read_to_string(skill.join("SKILL.md")).map_err(RpcError::internal)?;
            let broken = || RpcError::internal(format!("{} has no description", skill.display()));
            let fields = front_matter(&text).ok_or_else(broken)?;
            // A skill only the user may call is not the model's to pick.
            if fields
                .get("disable-model-invocation")
                .is_some_and(|value| value.eq_ignore_ascii_case("true"))
            {
                continue;
            }
            let (name, description) = fields
                .get("name")
                .zip(fields.get("description"))
                .ok_or_else(broken)?;
            list.push_str(&format!("\n- {plugin}:{name}: {description}"));
        }
    }
    list.push_str(
        "\n\n### How to use skills\n\
         - Trigger rules: If the user names a skill (with `$SkillName` or plain text) OR the task \
         clearly matches a skill's description shown above, you must use that skill for that turn. \
         Multiple mentions mean use them all. Do not carry skills across turns unless re-mentioned.\n\
         - Missing/blocked: If a named skill isn't in the list or the path can't be read, say so \
         briefly and continue with the best fallback.\n\
         - After deciding to use a skill, open and read its `SKILL.md` completely before taking task \
         actions. If a read is truncated or paginated, continue until EOF.\n\
         - When `SKILL.md` references relative paths or `${CLAUDE_SKILL_DIR}`, resolve them from the \
         directory containing that `SKILL.md`. A skill it names without a plugin is the one listed above.",
    );
    Ok(list)
}

/// The home Codex reads its config and installed plugins from: `CODEX_HOME`, else `~/.codex`.
pub(super) fn codex_home(var: &impl Fn(&str) -> Option<OsString>) -> Option<PathBuf> {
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
