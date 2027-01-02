use super::user_moo;
use crate::Role;
use crate::brief;
use crate::claude_code::Permission;
use crate::hooks::{LIMIT, TURN_END_LIMIT};
use crate::id::AgentId;
use crate::launch_files::{
    Bin, Start, discard_dir, is_symlink, replace_file, replace_text, version_output,
};
use crate::plugins::{PLUGINS, materialize_selected};
use contracts::agent::PermissionMode;
use rpc::{RpcError, code};
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub(crate) const BIN: Bin = Bin {
    variable: "ROUNDUP_OPENCODE_BIN",
    name: "opencode",
    product: "OpenCode",
};
const MANIFEST: &str = ".claude-plugin/plugin.json";
const BRIEF: &str = "brief.md";
const TURNS: (&str, &str) = ("turns.js", include_str!("turns.js"));

#[derive(Clone, Copy)]
pub(crate) struct Request<'a> {
    pub data: &'a Path,
    pub id: &'a str,
    pub attempt: &'a str,
    pub cwd: &'a Path,
    pub prompt: Option<&'a str>,
    pub model: Option<&'a str>,
    pub mcp: bool,
    pub reports: bool,
    pub role: Role,
    pub rup: &'a Path,
    pub resume: Option<&'a str>,
    pub permission: Permission,
    pub machine: Option<&'a str>,
}

fn agents_dir(data: &Path) -> PathBuf {
    data.join("agents")
}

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

fn socket_folder(socket: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    let Some(folder) = socket.parent() else {
        return false;
    };
    !is_symlink(folder)
        && std::fs::create_dir_all(folder).is_ok()
        && std::fs::set_permissions(folder, std::fs::Permissions::from_mode(0o700)).is_ok()
}

fn moo_dir(plugin_dir: &Path) -> PathBuf {
    plugin_dir.join("moo")
}

pub(crate) fn launch(
    request: &Request<'_>,
) -> Result<(Vec<String>, BTreeMap<String, String>), RpcError> {
    launch_with(|name| std::env::var_os(name), request)
}

pub(crate) fn launch_with(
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
    let Start {
        id,
        program,
        cwd,
        mut env,
    } = Start::checked(
        &BIN,
        &var,
        (request.id, request.data),
        request.cwd,
        request.rup,
    )?;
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
    let socket = inbox_socket(&var, request.data, id).filter(|socket| socket_folder(socket));
    let plugin = plugin_script(
        rup,
        id,
        request.attempt,
        request.model.filter(|_| request.resume.is_none()),
        socket.as_deref(),
        request.prompt.is_none(),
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
    replace_text(&dir.join(TURNS.0), TURNS.1).map_err(RpcError::internal)?;
    replace_text(&dir.join("index.js"), &plugin).map_err(RpcError::internal)?;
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
    replace_text(
        &brief_path,
        &brief::text(request.role, request.mcp, request.reports),
    )
    .map_err(RpcError::internal)?;
    let mut argv = vec![
        program.to_string_lossy().into_owned(),
        cwd.to_string_lossy().into_owned(),
    ];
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
    env.insert(
        "OPENCODE_CONFIG_CONTENT".to_owned(),
        Value::Object(config).to_string(),
    );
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
    version_output(program)?
        .split_whitespace()
        .next_back()?
        .trim_start_matches('v')
        .split('.')
        .next()?
        .parse()
        .ok()
}

pub(super) fn plugin_script(
    rup: &str,
    id: AgentId,
    attempt: &str,
    model: Option<&str>,
    socket: Option<&Path>,
    idle_at_start: bool,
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
         import {{ turns }} from \"./{turns}\";\n\
         \n\
         const SOCKET = {socket};\n\
         const OWN = \"{own}\";\n\
         const LINE_MAX = 1048576;\n\
         let last;\n\
         let session;\n\
         let answered;\n\
         const signal = (payload, limit = {LIMIT}) => {{\n\
         \x20 try {{\n\
         \x20   spawnSync({rup}, [\"signal\", {id}], {{\n\
         \x20     input: JSON.stringify(payload),\n\
         \x20     env: {{ ...process.env, ROUNDUP_ATTEMPT: {attempt} }},\n\
         \x20     stdio: [\"pipe\", \"ignore\", \"ignore\"],\n\
         \x20     timeout: limit * 1000,\n\
         \x20   }});\n\
         \x20 }} catch {{}}\n\
         }};\n\
         const send = (input, output) => signal({{ type: \"chat.message\", input, output }});\n\
         const turn = turns(signal);\n\
         const WRITERS = [\"write\", \"edit\", \"patch\"];\n\
         const tool = (type, directory, event) => {{\n\
         \x20 if (event?.tool !== \"shell\" && !WRITERS.includes(event?.tool)) return;\n\
         \x20 const patch = event.input?.patchText;\n\
         \x20 const files = event.result?.metadata?.files ?? (typeof patch === \"string\" ? [...patch.matchAll(/^\\*\\*\\* (?:Add|Update|Delete) File: (.+)$/gm)].map((found) => ({{ file: found[1] }})) : undefined);\n\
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
         \x20   if (typeof sessionID !== \"string\" || !sessionID.startsWith(\"ses_\")) return {{ ok: false, error: \"{no_session}\" }};\n\
         \x20   if (!Number.isInteger(request.id) || typeof request.text !== \"string\") return {{ ok: false, error: \"bad request\" }};\n\
         \x20   const id = `${{OWN}}${{sessionID.slice(4)}}_${{request.id}}`;\n\
         \x20   const message = await ctx.session.prompt({{ sessionID, id, text: request.text, delivery: \"queue\" }});\n\
         \x20   return message?.id === id ? {{ ok: true, id }} : {{ ok: false, error: \"not acknowledged\" }};\n\
         \x20 }} catch (error) {{\n\
         \x20   return {{ ok: false, error: String(error?.message ?? error).slice(0, 200) }};\n\
         \x20 }}\n\
         }};\n\
         const finish = async (sessionID, read) => {{\n\
         \x20 try {{\n\
         \x20   const {{ parent, messages }} = await read(sessionID);\n\
         \x20   const answer = messages.findLast((message) => message.role === \"user\" || message.role === \"assistant\");\n\
         \x20   if (parent || answer?.role !== \"assistant\" || answer.id === answered) return;\n\
         \x20   const text = answer.parts.filter((part) => part.type === \"text\").map((part) => part.text).join(\"\\n\");\n\
         \x20   if (!text) return;\n\
         \x20   answered = answer.id;\n\
         \x20   signal({{ type: \"session.idle\", sessionID, text }}, {TURN_END_LIMIT});\n\
         \x20 }} catch {{}}\n\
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
         export const RoundupSignal = async (input) => {{\n\
         \x20 return {{\n\
         \x20   config: async () => {{\n\
         \x20     if ({idle_at_start}) turn.ready();\n\
         \x20   }},\n\
         \x20   event: async ({{ event }}) => {{\n\
         \x20     turn.oneX(event);\n\
         \x20     if (event?.type !== \"session.idle\") return;\n\
         \x20     await finish(event.properties?.sessionID, async (id) => {{\n\
         \x20       const about = await input.client.session.get({{ path: {{ id }} }});\n\
         \x20       const read = await input.client.session.messages({{ path: {{ id }} }});\n\
         \x20       return {{\n\
         \x20         parent: about.data.parentID,\n\
         \x20         messages: read.data.map(({{ info, parts }}) => ({{ id: info.id, role: info.role, parts }})),\n\
         \x20       }};\n\
         \x20     }});\n\
         \x20   }},\n\
         \x20   \"chat.message\": async (input, output) => {{\n\
         \x20     if (!input?.sessionID || turn.mine(input.sessionID)) send(input, output);\n\
         \x20   }},\n\
         \x20   \"experimental.text.complete\": async (input, output) => turn.text(input?.sessionID, output?.text),\n\
         \x20 }};\n\
         }};\n\
         \n\
         const watch = async (ctx) => {{\n\
         \x20 try {{\n\
         \x20   for await (const event of ctx.event.subscribe()) turn.twoX(event);\n\
         \x20 }} catch {{}}\n\
         }};\n\
         const subagent = async (ctx, sessionID) => {{\n\
         \x20 try {{\n\
         \x20   turn.born(sessionID, (await ctx.session.get({{ sessionID }})).parentID);\n\
         \x20 }} catch {{}}\n\
         \x20 return !turn.mine(sessionID);\n\
         }};\n\
         \n\
         export default {{\n\
         \x20 id: \"roundup\",\n\
         \x20 server: RoundupSignal,\n\
         \x20 setup(ctx) {{\n\
         \x20   const pin = {pin};\n\
         {resolve}\
         \x20   ctx.session.hook(\"prompt\", async (event) => {{\n\
         \x20     const named = typeof event?.sessionID === \"string\" && event.sessionID.startsWith(\"ses_\");\n\
         \x20     if (named && (await subagent(ctx, event.sessionID))) return;\n\
         \x20     if (named) session = event.sessionID;\n\
         \x20     if (typeof event?.messageID === \"string\" && event.messageID.startsWith(OWN)) return;\n\
         \x20     if (pin && event?.sessionID) {{\n\
         \x20       try {{ await ctx.session.switchModel({{ sessionID: event.sessionID, model: pin }}); }} catch {{}}\n\
         \x20     }}\n\
         \x20     const text = event?.prompt?.text;\n\
         \x20     if (!text || text === last) return;\n\
         \x20     last = text;\n\
         \x20     send({{ sessionID: event?.sessionID }}, {{ message: {{ role: \"user\" }}, parts: [{{ type: \"text\", text }}] }});\n\
         \x20   }});\n\
         \x20   ctx.session.hook(\"experimental.idle\", (event) => finish(event?.sessionID, async (sessionID) => {{\n\
         \x20     const about = await ctx.session.get({{ sessionID }});\n\
         \x20     const read = await ctx.session.context({{ sessionID }});\n\
         \x20     return {{\n\
         \x20       parent: about.parentID,\n\
         \x20       messages: read.map((message) => ({{ id: message.id, role: message.type, parts: message.content ?? [] }})),\n\
         \x20     }};\n\
         \x20   }}));\n\
         \x20   const directory = ctx.location?.directory;\n\
         \x20   ctx.tool?.hook(\"execute.before\", (event) => tool(\"tool.execute.before\", directory, event));\n\
         \x20   ctx.tool?.hook(\"execute.after\", (event) => tool(\"tool.execute.after\", directory, event));\n\
         \x20   listen(ctx);\n\
         \x20   watch(ctx);\n\
         \x20 }},\n\
         }};\n",
        own = super::inbox::ID_PREFIX,
        turns = TURNS.0,
        no_session = super::inbox::NO_SESSION,
    ))
}

pub(crate) fn discard(data: &Path, id: &str) -> std::io::Result<()> {
    let Some(id) = AgentId::parse(id) else {
        return Ok(());
    };
    discard_dir(&plugin_dir(data, id))
}

#[cfg(test)]
mod ev12447_tests {
    use super::major_version;
    use crate::launch_files::lingering_engine;
    use std::time::{Duration, Instant};

    #[test]
    fn ev12447b_an_opencode_start_with_a_lingering_wrapper_returns() {
        let (_dir, path) = lingering_engine();
        let started = Instant::now();
        let major = major_version(&path);
        assert!(started.elapsed() < Duration::from_secs(6));
        assert_eq!(major, None);
    }
}
