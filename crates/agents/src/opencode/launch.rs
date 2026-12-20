//! OA2, OA10, OA11: what an Agent's OpenCode is started with: its project as the TUI's
//! positional, optional `--standalone`/`--auto` on 2.x, `--session` on resume, the opening prompt
//! as `--prompt`, and roundup's own settings in `OPENCODE_CONFIG_CONTENT`, which the vendor merges
//! over the user's config instead of replacing it (P4).

use super::user_moo;
use crate::Role;
use crate::brief;
use crate::claude_code::Permission;
use crate::guard::marks::PROJECT_DATA;
use crate::id::AgentId;
use crate::launch_files::{
    discard_dir, is_symlink, path_with, replace_file, replace_text, resolve,
};
use crate::plugins::{PLUGINS, materialize_selected};
use contracts::agent::PermissionMode;
use rpc::{RpcError, code};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

const BIN_VARIABLE: &str = "ROUNDUP_OPENCODE_BIN";
/// Every plugin of the pinned bundle carries this manifest, so it checks the pinned versions.
const MANIFEST: &str = ".claude-plugin/plugin.json";
/// The Brief's file in the plugin folder, so `discard` takes it away with the folder.
const BRIEF: &str = "brief.md";

#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    /// The Project's data folder (N1), where the plugin folder goes.
    pub data: &'a Path,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    pub prompt: Option<&'a str>,
    pub model: Option<&'a str>,
    /// M2219: whether the `roundup` MCP server is configured.
    pub mcp: bool,
    pub role: Role,
    pub rup: &'a Path,
    pub resume: Option<&'a str>,
    pub permission: Permission,
    pub machine: Option<&'a str>,
}

/// `ROUNDUP_OPENCODE_BIN`, else `opencode`; a variable set to nothing counts as unset.
pub(super) fn bin(var: impl Fn(&str) -> Option<OsString>) -> OsString {
    var(BIN_VARIABLE)
        .filter(|bin| !bin.is_empty())
        .unwrap_or_else(|| "opencode".into())
}

#[cfg(not(any(test, feature = "test-support")))]
pub(super) fn env_bin() -> OsString {
    bin(|name| std::env::var_os(name))
}

fn agents_dir(data: &Path) -> PathBuf {
    data.join("agents")
}

/// The folder of the naming plugin, a package the config's `plugin` list names by path.
fn plugin_dir(data: &Path, id: AgentId) -> PathBuf {
    agents_dir(data).join(format!("{id}.opencode"))
}

pub(crate) fn inbox_socket(
    var: impl Fn(&str) -> Option<OsString>,
    data: &Path,
    id: AgentId,
) -> Option<PathBuf> {
    let temp = var("TMPDIR")
        .filter(|dir| !dir.is_empty())
        .map_or_else(|| PathBuf::from("/tmp"), PathBuf::from);
    super::inbox::socket_path(&temp, &plugin_dir(data, id))
}

fn socket_folder(socket: &Path) -> Result<(), RpcError> {
    use std::os::unix::fs::PermissionsExt;
    let Some(folder) = socket.parent() else {
        return Ok(());
    };
    if is_symlink(folder) {
        return Err(RpcError::new(
            code::INVALID_PARAMS,
            format!("{} is a symlink", folder.display()),
        ));
    }
    std::fs::create_dir_all(folder).map_err(RpcError::internal)?;
    std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700))
        .map_err(RpcError::internal)
}

/// Where the pinned moo.md plugin unpacks, inside the naming plugin's folder so `discard` removes both.
fn moo_dir(plugin_dir: &Path) -> PathBuf {
    plugin_dir.join("moo")
}

/// OA2: the argv and environment of one launch, after its plugin folder is written.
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
            "the OpenCode Adapter cannot start on machine {machine}: its plugin folder and rup are this Mac's own"
        )));
    }
    if let Some(conversation) = request.resume
        && !super::hook::is_session_id(conversation)
    {
        return Err(invalid(format!(
            "{conversation:?} is not an OpenCode session id"
        )));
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
    // A13: a symlinked agents folder, or one where the plugin folder goes, could land a write
    // anywhere, so refuse before anything is written.
    let agents = agents_dir(request.data);
    let dir = plugin_dir(request.data, id);
    let moo = moo_dir(&dir);
    for path in [&agents, &dir, &moo] {
        if is_symlink(path) {
            return Err(invalid(format!("{} is a symlink", path.display())));
        }
    }
    let rup = request
        .rup
        .to_str()
        .ok_or_else(|| RpcError::internal("rup path is not UTF-8"))?;
    let socket = inbox_socket(&var, request.data, id);
    if let Some(socket) = &socket {
        socket_folder(socket)?;
    }
    let plugin = plugin_script(
        rup,
        id,
        request.attempt,
        request.model.filter(|_| request.resume.is_none()),
        socket.as_deref(),
    )?;
    let dir_path = dir
        .to_str()
        .ok_or_else(|| RpcError::internal("plugin folder path is not UTF-8"))?;
    let moo_path = moo
        .to_str()
        .ok_or_else(|| RpcError::internal("moo plugin folder path is not UTF-8"))?;
    let bundle_moo = !user_moo::is_user_managed(&var, &cwd);
    let mut plugins = vec![dir_path];
    if bundle_moo {
        plugins.push(moo_path);
    }
    let mut config = serde_json::Map::new();
    config.insert("plugin".into(), json!(plugins));
    config.insert("theme".into(), json!("system"));
    let brief_path = dir.join(BRIEF);
    config.insert(
        "instructions".into(),
        json!([brief_path
            .to_str()
            .ok_or_else(|| RpcError::internal("brief path is not UTF-8"))?]),
    );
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
    apply_permission_config(&mut config, request.permission);
    std::fs::create_dir_all(&dir).map_err(RpcError::internal)?;
    replace_file(
        &dir.join("package.json"),
        &json!({"name": "roundup-signal", "type": "module", "main": "index.js"}),
    )
    .map_err(RpcError::internal)?;
    replace_text(&dir.join("index.js"), &plugin).map_err(RpcError::internal)?;
    // moo's plugin reads every plugin folder and `package.json` beside `opencode/`; it has no
    // dependency to install.
    if bundle_moo {
        let names: Vec<&str> = PLUGINS
            .iter()
            .map(|(name, _)| *name)
            .chain(["opencode", "package.json"])
            .collect();
        materialize_selected(&moo, MANIFEST, &names).map_err(RpcError::internal)?;
    } else {
        discard_dir(&moo).map_err(RpcError::internal)?;
    }
    replace_text(&brief_path, &brief::text(request.role, request.mcp))
        .map_err(RpcError::internal)?;
    let mut argv = vec![
        program.to_string_lossy().into_owned(),
        cwd.to_string_lossy().into_owned(),
    ];
    // 2.x uses a shared service ignoring OPENCODE_CONFIG_CONTENT; 1.x rejects --standalone/--auto.
    let two_x = major_version(&program).is_some_and(|major| major >= 2);
    if two_x {
        argv.push("--standalone".to_owned());
        if request.permission == Permission::Selected(PermissionMode::Auto) {
            argv.push("--auto".to_owned());
        }
    }
    if let Some(conversation) = request.resume {
        argv.extend(["--session".to_owned(), conversation.to_owned()]);
    }
    if let Some(prompt) = request.prompt {
        argv.extend(["--prompt".to_owned(), prompt.to_owned()]);
    }
    // A43: the folder of `rup`, then the `PATH` this process has.
    let path = path_with(rup_dir, var("PATH"));
    let mut env = BTreeMap::from([
        (
            "OPENCODE_CONFIG_CONTENT".to_owned(),
            Value::Object(config).to_string(),
        ),
        ("ROUNDUP_AGENT_ID".to_owned(), id.to_string()),
        ("ROUNDUP_AGENT".to_owned(), id.to_string()),
        (
            PROJECT_DATA.to_owned(),
            request.data.to_string_lossy().into_owned(),
        ),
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

fn apply_permission_config(config: &mut serde_json::Map<String, Value>, permission: Permission) {
    match permission {
        Permission::Bypass => {
            config.insert("permission".into(), json!("allow"));
        }
        Permission::Selected(PermissionMode::AcceptEdits) => {
            config.insert("permission".into(), json!({"edit": "allow"}));
        }
        Permission::Selected(PermissionMode::Plan) => {
            config.insert("default_agent".into(), json!("plan"));
        }
        Permission::Selected(PermissionMode::Auto | PermissionMode::Default)
        | Permission::Inherit => {}
    }
}

fn major_version(program: &Path) -> Option<u32> {
    use wait_timeout::ChildExt;
    let mut child = rpc::busy::command(program)
        .arg("--version")
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    if child
        .wait_timeout(std::time::Duration::from_secs(5))
        .ok()?
        .is_none()
    {
        let _ = child.kill();
        let _ = child.wait();
        return None;
    }
    let mut text = String::new();
    std::io::Read::read_to_string(&mut child.stdout.take()?, &mut text).ok()?;
    text.split_whitespace()
        .next_back()?
        .trim_start_matches('v')
        .split('.')
        .next()?
        .parse()
        .ok()
}

/// A9254c, SCW1: zero-dependency OpenCode plugin that pipes each first user prompt and, on 2.x,
/// each writing or shell call's paths to `rup signal`; it swallows errors. 1.x runs the named
/// export's `chat.message` hook; 2.x ignores V1 plugins and runs the default export's `prompt`
/// hook, which may repeat a prompt, so the plugin sends each text once. On 2.x the shared service
/// ignores the launch's `model` config once it has run any session, and the TUI re-asserts its own
/// selection before each prompt, so the hook pins the launch's model on every prompt admission,
/// and the `experimental.model.resolve` hook pins it once more as the model resolves.
fn plugin_script(
    rup: &str,
    id: AgentId,
    attempt: &str,
    model: Option<&str>,
    socket: Option<&Path>,
) -> Result<String, RpcError> {
    let socket = match socket {
        Some(path) => serde_json::to_string(
            path.to_str()
                .ok_or_else(|| RpcError::internal("plugin socket path is not UTF-8"))?,
        )
        .map_err(RpcError::internal)?,
        None => "null".to_owned(),
    };
    let rup = serde_json::to_string(rup).map_err(RpcError::internal)?;
    let id = serde_json::to_string(&id.to_string()).map_err(RpcError::internal)?;
    let attempt = serde_json::to_string(attempt).map_err(RpcError::internal)?;
    let pin = match model.and_then(|value| value.split_once('/')) {
        Some((provider, model_id)) => {
            let provider = serde_json::to_string(provider).map_err(RpcError::internal)?;
            let model_id = serde_json::to_string(model_id).map_err(RpcError::internal)?;
            format!("{{ providerID: {provider}, id: {model_id} }}")
        }
        None => "null".to_owned(),
    };
    let resolve = if pin == "null" {
        String::new()
    } else {
        "\x20   let resolved = false;\n\
             \x20   ctx.session.hook(\"experimental.model.resolve\", (event) => {\n\
             \x20     if (resolved) return;\n\
             \x20     resolved = true;\n\
             \x20     event.model = pin;\n\
             \x20   });\n"
            .to_owned()
    };
    Ok(format!(
        "import {{ spawnSync }} from \"node:child_process\";\n\
         import {{ chmodSync, rmSync }} from \"node:fs\";\n\
         import {{ createServer }} from \"node:net\";\n\
         \n\
         const SOCKET = {socket};\n\
         const OWN = \"{own}\";\n\
         const LINE_MAX = 1048576;\n\
         let last;\n\
         let session;\n\
         const signal = (payload) => {{\n\
         \x20 try {{\n\
         \x20   spawnSync({rup}, [\"signal\", {id}], {{\n\
         \x20     input: JSON.stringify(payload),\n\
         \x20     env: {{ ...process.env, ROUNDUP_ATTEMPT: {attempt} }},\n\
         \x20     stdio: [\"pipe\", \"ignore\", \"ignore\"],\n\
         \x20     timeout: 5000,\n\
         \x20   }});\n\
         \x20 }} catch {{}}\n\
         }};\n\
         const send = (input, output) => signal({{ type: \"chat.message\", input, output }});\n\
         const WRITERS = [\"write\", \"edit\", \"patch\"];\n\
         const tool = (type, directory, event) => {{\n\
         \x20 if (event?.tool !== \"shell\" && !(type === \"tool.execute.after\" && WRITERS.includes(event?.tool))) return;\n\
         \x20 const files = event.result?.metadata?.files;\n\
         \x20 signal({{\n\
         \x20   type,\n\
         \x20   tool: event.tool,\n\
         \x20   status: event.status,\n\
         \x20   directory,\n\
         \x20   path: event.input?.path,\n\
         \x20   files: Array.isArray(files) ? files.map((file) => file?.file) : undefined,\n\
         \x20 }});\n\
         }};\n\
         \n\
         const deliver = async (ctx, line) => {{\n\
         \x20 try {{\n\
         \x20   const request = JSON.parse(line);\n\
         \x20   const sessionID = session ?? request.session;\n\
         \x20   if (typeof sessionID !== \"string\" || !sessionID.startsWith(\"ses_\")) return {{ ok: false, error: \"no session\" }};\n\
         \x20   if (!Number.isInteger(request.id) || typeof request.text !== \"string\") return {{ ok: false, error: \"bad request\" }};\n\
         \x20   const id = `${{OWN}}${{sessionID.slice(4)}}_${{request.id}}`;\n\
         \x20   const message = await ctx.session.prompt({{ sessionID, id, text: request.text, delivery: \"queue\" }});\n\
         \x20   return message?.id === id ? {{ ok: true, id }} : {{ ok: false, error: \"not acknowledged\" }};\n\
         \x20 }} catch (error) {{\n\
         \x20   return {{ ok: false, error: String(error?.message ?? error).slice(0, 200) }};\n\
         \x20 }}\n\
         }};\n\
         const listen = (ctx) => {{\n\
         \x20 if (!SOCKET) return;\n\
         \x20 try {{ rmSync(SOCKET, {{ force: true }}); }} catch {{}}\n\
         \x20 const server = createServer((socket) => {{\n\
         \x20   let line = \"\";\n\
         \x20   socket.setEncoding(\"utf8\");\n\
         \x20   socket.on(\"error\", () => {{}});\n\
         \x20   socket.on(\"data\", (chunk) => {{\n\
         \x20     line += chunk;\n\
         \x20     const end = line.indexOf(\"\\n\");\n\
         \x20     if (end < 0) {{\n\
         \x20       if (line.length > LINE_MAX) socket.destroy();\n\
         \x20       return;\n\
         \x20     }}\n\
         \x20     socket.removeAllListeners(\"data\");\n\
         \x20     deliver(ctx, line.slice(0, end)).then((reply) => socket.end(JSON.stringify(reply) + \"\\n\"));\n\
         \x20   }});\n\
         \x20 }});\n\
         \x20 server.on(\"error\", () => {{}});\n\
         \x20 server.listen(SOCKET, () => {{\n\
         \x20   try {{ chmodSync(SOCKET, 0o600); }} catch {{}}\n\
         \x20 }});\n\
         \x20 server.unref?.();\n\
         }};\n\
         \n\
         export const RoundupSignal = async () => ({{\n\
         \x20 \"chat.message\": async (input, output) => send(input, output),\n\
         }});\n\
         \n\
         export default {{\n\
         \x20 id: \"roundup\",\n\
         \x20 setup(ctx) {{\n\
         \x20   const pin = {pin};\n\
         {resolve}\
         \x20   ctx.session.hook(\"prompt\", async (event) => {{\n\
         \x20     if (typeof event?.sessionID === \"string\" && event.sessionID.startsWith(\"ses_\")) session = event.sessionID;\n\
         \x20     if (typeof event?.messageID === \"string\" && event.messageID.startsWith(OWN)) return;\n\
         \x20     if (pin && event?.sessionID) {{\n\
         \x20       try {{ await ctx.session.switchModel({{ sessionID: event.sessionID, model: pin }}); }} catch {{}}\n\
         \x20     }}\n\
         \x20     const text = event?.prompt?.text;\n\
         \x20     if (!text || text === last) return;\n\
         \x20     last = text;\n\
         \x20     send({{ sessionID: event?.sessionID }}, {{ message: {{ role: \"user\" }}, parts: [{{ type: \"text\", text }}] }});\n\
         \x20   }});\n\
         \x20   const directory = ctx.location?.directory;\n\
         \x20   ctx.tool?.hook(\"execute.before\", (event) => tool(\"tool.execute.before\", directory, event));\n\
         \x20   ctx.tool?.hook(\"execute.after\", (event) => tool(\"tool.execute.after\", directory, event));\n\
         \x20   listen(ctx);\n\
         \x20 }},\n\
         }};\n",
        own = super::inbox::ID_PREFIX,
    ))
}

/// Delete what `launch` wrote for Agent `id`, and nothing beside it.
pub(crate) fn discard(data: &Path, id: &str) -> std::io::Result<()> {
    let Some(id) = AgentId::parse(id) else {
        return Ok(());
    };
    discard_dir(&plugin_dir(data, id))
}
