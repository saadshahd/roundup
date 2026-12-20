//! What a launch is: the argv, the files and the permission mode, decided from facts already
//! read. Nothing here touches the disk, the environment or the clock; `write` reads the facts and
//! then writes the plan.
#![deny(clippy::fn_params_excessive_bools, clippy::too_many_lines)]

use crate::id::AgentId;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::sync::PoisonError;

use rpc::RpcError;
use serde_json::{Map, Value, json};
use shlex::try_quote;

use super::super::models::{LaunchFacts, LaunchMode, Lean, Permission, permission_mode};
use super::super::profiles::profile;
use super::super::{extras, start_settings};
use super::paths::Paths;
use super::{INTENT_MISSING, Launcher, STATE_EVENTS};
use crate::brief::{self, Role};

/// The facts of one launch that `write` reads before the plan is made.
pub(super) struct Facts {
    /// The user's and Project's settings, read to decide roundup's own keys, never written.
    pub carried: Value,
    /// Roundup's defaults for the keys no source of the user's sets ([`defaults`]).
    pub defaults: Map<String, Value>,
    pub missing_intent: bool,
    /// MC80: the bundled plugins a Machine's launch is given by name.
    pub bundled: Vec<String>,
    pub delivery: extras::Delivery,
    /// The Agent's `PATH`.
    pub path: OsString,
    /// The `rup` the Agent's hooks and MCP server run: this Mac's, or the one on its Machine.
    pub rup: PathBuf,
    /// The mode Claude Code takes when none is chosen.
    pub inherited_mode: String,
    pub socket: PathBuf,
}

const DEFAULTS: [(&str, &str); 2] = [("outputStyle", "hold:Plain"), ("theme", "auto")];

pub(super) fn defaults(carried: &Value) -> Map<String, Value> {
    DEFAULTS
        .iter()
        .filter(|(key, _)| carried.get(key).is_none())
        .map(|(key, value)| ((*key).to_owned(), json!(value)))
        .collect()
}

/// Who is launched, where and how.
pub(super) struct Spec<'a> {
    pub launcher: &'a Launcher,
    pub id: AgentId,
    pub attempt: &'a str,
    pub role: Role,
    pub lean: Option<Lean>,
    pub resume: Option<&'a str>,
    pub facts: &'a LaunchFacts,
    pub paths: &'a Paths,
}

/// Everything `write` puts on disk and returns, in the order it does.
pub(super) struct Plan {
    pub settings: Value,
    pub mcp_config: Option<Value>,
    pub brief: String,
    /// The extras' skills a plugin folder of their own links.
    pub skills: Vec<(String, PathBuf)>,
    pub bundled: Vec<String>,
    /// `None` clears the Agent's note: bypass wins over any set mode.
    pub mode: Option<LaunchMode>,
    /// The socket the Agent's messaging endpoint is made at; a stale one is removed first.
    pub socket: PathBuf,
    pub argv: Vec<String>,
}

impl Spec<'_> {
    fn mcp(&self) -> bool {
        !self.facts.mcp_off
    }
}

pub(super) fn plan(spec: &Spec<'_>, facts: Facts) -> Result<Plan, RpcError> {
    let settings = settings(spec, &facts)?;
    let mcp_config = mcp_config(spec, &facts);
    let brief = brief(spec, &facts);
    let mode = mode(spec, &facts);
    let argv = argv(spec, &facts, mcp_config.is_some(), mode.as_ref());
    Ok(Plan {
        settings,
        mcp_config,
        brief,
        skills: facts.delivery.skills,
        bundled: facts.bundled,
        mode,
        socket: facts.socket,
        argv,
    })
}

fn settings(spec: &Spec<'_>, facts: &Facts) -> Result<Value, RpcError> {
    let mut own = settings_json(spec, facts)?;
    if spec.role == Role::Door && spec.mcp() {
        own.pointer_mut("/permissions")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| RpcError::internal("settings lack the permissions"))?
            .insert(
                "allow".into(),
                json!(
                    brief::door_tools()
                        .filter(|name| *name != "terminal_write")
                        .map(|name| format!("mcp__roundup__{name}"))
                        .collect::<Vec<_>>()
                ),
            );
    }
    if spec.lean.is_none() {
        let hook = own
            .pointer_mut("/hooks/SessionStart/0/hooks/1")
            .and_then(Value::as_object_mut)
            .ok_or_else(|| RpcError::internal("settings lack the context hook"))?;
        let command = hook
            .get("command")
            .and_then(Value::as_str)
            .ok_or_else(|| RpcError::internal("context hook has no command"))?
            .to_owned();
        let brief =
            spec.paths.brief.to_str().ok_or_else(|| {
                RpcError::new(rpc::code::INVALID_PARAMS, "Brief path is not UTF-8")
            })?;
        hook.insert(
            "command".into(),
            json!(format!(
                "ROUNDUP_BRIEF_FILE={} {command}",
                try_quote(brief).map_err(RpcError::internal)?
            )),
        );
    }
    // A3507b: only roundup's own keys; Claude Code loads the user's sources itself.
    let mut settings = own;
    let fields = settings
        .as_object_mut()
        .ok_or_else(|| RpcError::internal("settings are not an object"))?;
    fields.extend(facts.defaults.clone());
    if spec.facts.permission == Permission::Bypass {
        fields.insert("skipDangerousModePermissionPrompt".into(), json!(true));
        // Roundup has already checked its Route and actor authority. Claude's
        // inbox class vocabulary differs from the launch-mode label on our notes.
        fields.insert("crossSessionInbound".into(), json!("accept"));
    }
    if !spec.facts.extra_dirs.is_empty() {
        // U9571d: a directory the launch's own settings name is trusted, so Claude Code asks no
        // "add this directory" question that would hold the first prompt.
        let permissions = fields
            .entry("permissions")
            .or_insert_with(|| json!({}))
            .as_object_mut()
            .ok_or_else(|| RpcError::internal("settings permissions are not an object"))?;
        permissions.insert("additionalDirectories".into(), json!(spec.facts.extra_dirs));
    }
    if let Some(theirs) = &spec.facts.start_settings {
        // ST1: the starter's keys join roundup's; roundup's value wins on a shared key.
        start_settings::merge(&mut settings, theirs);
        // ST5: the file names the mode the launch's argv does.
        if start_settings::mode_of(theirs).is_some() {
            let mode = start_mode(spec).unwrap_or("bypassPermissions");
            if let Some(permissions) = settings
                .pointer_mut("/permissions")
                .and_then(Value::as_object_mut)
            {
                permissions.insert("defaultMode".into(), json!(mode));
            }
        }
    }
    Ok(settings)
}

/// ST5: the mode `settings` and the user's choice settle on: the user's field wins over the
/// starter's; `None` under bypass.
fn start_mode<'a>(spec: &'a Spec<'_>) -> Option<&'a str> {
    match spec.facts.permission {
        Permission::Bypass => None,
        Permission::Selected(mode) => Some(permission_mode(mode)),
        Permission::Inherit => spec
            .facts
            .start_settings
            .as_ref()
            .and_then(start_settings::mode_of),
    }
}

/// A20: the hook command, not the program, carries the launch's Attempt.
/// A43: `path` is the Agent's `PATH` in Claude Code's `env`, and `ROUNDUP_AGENT_ID` its id.
fn settings_json(spec: &Spec<'_>, facts: &Facts) -> Result<Value, RpcError> {
    let agent_id = spec.id.to_string();
    let rup = try_quote(
        facts
            .rup
            .to_str()
            .ok_or_else(|| RpcError::internal("rup path is not UTF-8"))?,
    )
    .map_err(RpcError::internal)?;
    let id = try_quote(&agent_id).map_err(RpcError::internal)?;
    let attempt = try_quote(spec.attempt).map_err(RpcError::internal)?;
    let signal_hook = json!({
        "type": "command",
        "command": format!("ROUNDUP_ATTEMPT={attempt} {rup} signal {id}"),
        "timeout": 5,
    });
    let signal = json!([{ "hooks": [signal_hook.clone()] }]);
    let session_start = json!([{ "hooks": [
        signal_hook,
        { "type": "command", "command": format!("{rup} context {id}"), "timeout": 5 },
    ] }]);
    // PVA5: the second hook waits up to 3 s for roundup's verdict (A8473a amended).
    let permission = json!([{ "hooks": [
        signal_hook.clone(),
        { "type": "command", "command": format!("{rup} permission {id}"), "timeout": 5 },
    ] }]);
    let tool_signal = json!([{ "hooks": [
        signal_hook.clone(),
        { "type": "command", "command": format!("{rup} urgent {id}"), "timeout": 5 },
    ] }]);
    let hooks: Map<String, Value> = STATE_EVENTS
        .iter()
        .chain(&super::super::background::BACKGROUND_EVENTS)
        .map(|event| {
            let hook = match *event {
                "SessionStart" => &session_start,
                "PreToolUse" | "PostToolUse" => &tool_signal,
                "PermissionRequest" => &permission,
                _ => &signal,
            };
            ((*event).to_owned(), hook.clone())
        })
        .collect();
    let mut settings = Map::new();
    settings.insert("hooks".into(), Value::Object(hooks));
    if spec.mcp() {
        settings.insert(
            "permissions".into(),
            json!({ "allow": ["mcp__roundup__*"] }),
        );
    }
    // LC14: Claude Code's status line keeps the one line on screen for the whole session.
    if facts.missing_intent {
        settings.insert(
            "statusLine".into(),
            json!({
                "type": "command",
                "command": format!("printf %s {}", try_quote(INTENT_MISSING).map_err(RpcError::internal)?),
            }),
        );
    }
    settings.insert("env".into(), Value::Object(env(spec, facts, agent_id)));
    Ok(Value::Object(settings))
}

pub(super) const NO_FLICKER: &str = "CLAUDE_CODE_NO_FLICKER";
pub(super) const ALTERNATE_SCREEN: &str = "CLAUDE_CODE_DISABLE_ALTERNATE_SCREEN";
pub(super) const CODE_MODE: &str = "CLAUDE_CODE_EXPERIMENTAL_CODE_MODE";

/// Whether the launch's tool options leave Claude Code's Code Mode out: its own `--tools` list
/// or a deny rule of the user's.
fn restricts_tools(spec: &Spec<'_>, facts: &Facts) -> bool {
    let denies = facts
        .carried
        .pointer("/permissions/deny")
        .and_then(Value::as_array)
        .is_some_and(|rules| !rules.is_empty());
    denies || (spec.lean.is_some() && profile(spec.role).tools.is_some())
}

/// User env wins over defaults; identity, PATH and the named lean exclusion are explicit.
fn env(spec: &Spec<'_>, facts: &Facts, agent_id: String) -> Map<String, Value> {
    let mut env = Map::new();
    for (key, default) in [
        ("CLAUDE_CODE_ENABLE_FUNCTION_HOOKS", "1"),
        ("CLAUDE_CODE_PLUGIN_DIR_WATCH", "0"),
        // RLH2: Claude Code hands a session to its background service when its client exits.
        ("CLAUDE_CODE_DISABLE_BG_EXIT_HANDOFF", "1"),
        ("ENABLE_TOOL_SEARCH", "true"),
    ] {
        if facts
            .carried
            .get("env")
            .and_then(|env| env.get(key))
            .is_none()
            && !spec.launcher.user_defaults.contains(key)
        {
            env.insert(key.into(), default.into());
        }
    }
    // A3516f: a user who did not pick another renderer keeps fullscreen after failed starts.
    if facts
        .carried
        .get("tui")
        .is_none_or(|tui| tui.as_str() == Some("fullscreen"))
        && [NO_FLICKER, ALTERNATE_SCREEN].iter().all(|name| {
            facts.carried.pointer(&format!("/env/{name}")).is_none()
                && !spec.launcher.user_defaults.contains(name)
        })
    {
        env.insert(NO_FLICKER.into(), "1".into());
    }
    // A3516g: Claude Code warns at every start where tool options leave Code Mode out.
    if restricts_tools(spec, facts)
        && (facts
            .carried
            .pointer(&format!("/env/{CODE_MODE}"))
            .is_some()
            || spec.launcher.user_defaults.contains(CODE_MODE))
    {
        env.insert(CODE_MODE.into(), "0".into());
    }
    env.insert("ROUNDUP_AGENT_ID".into(), agent_id.into());
    env.insert("PATH".into(), facts.path.to_string_lossy().into());
    env
}

/// `RUPD_SOCKET` is left out: Claude Code's environment, which the server inherits, has it.
fn mcp_config(spec: &Spec<'_>, facts: &Facts) -> Option<Value> {
    let mut servers = Map::new();
    if spec.mcp() {
        let mut server = Map::new();
        server.insert("type".into(), json!("stdio"));
        server.insert("command".into(), json!(facts.rup.to_string_lossy()));
        server.insert("args".into(), json!(["mcp", spec.id.to_string()]));
        if let Some(guide) = &spec.facts.naming_guide {
            server.insert("env".into(), json!({"ROUNDUP_NAMING_GUIDE": guide}));
        }
        servers.insert("roundup".into(), Value::Object(server));
    }
    servers.extend(facts.delivery.servers.clone());
    (!servers.is_empty()).then(|| json!({ "mcpServers": servers }))
}

fn brief(spec: &Spec<'_>, facts: &Facts) -> String {
    let mut brief = brief::text(spec.role, spec.mcp());
    if facts.missing_intent {
        brief = brief::without_intent(&brief);
    }
    // MC43: the file only adds after roundup's own text; an unreadable or empty one adds nothing.
    // MC49: a refused one leaves the last accepted text.
    if spec.role == Role::Door
        && let Some(text) = door_text(spec.launcher)
    {
        brief.push_str("\n\n");
        brief.push_str(text.trim_end());
        brief.push('\n');
    }
    brief
}

fn door_text(launcher: &Launcher) -> Option<String> {
    let text = launcher
        .door_file
        .as_ref()
        .and_then(|file| std::fs::read_to_string(file).ok())
        .filter(|text| !text.trim().is_empty());
    let mut accepted = launcher
        .door_accepted
        .lock()
        .unwrap_or_else(PoisonError::into_inner);
    match text {
        Some(text) if (launcher.door_refusal)(&text).is_some() => {}
        other => *accepted = other,
    }
    accepted.clone()
}

/// A note names the same selected or inherited mode as this launch.
fn mode(spec: &Spec<'_>, facts: &Facts) -> Option<LaunchMode> {
    match spec.facts.permission {
        Permission::Bypass => None,
        Permission::Selected(mode) => Some(LaunchMode {
            effective: permission_mode(mode).to_owned(),
            selected: Some(mode),
        }),
        Permission::Inherit => Some(LaunchMode {
            effective: start_mode(spec).map_or_else(|| facts.inherited_mode.clone(), str::to_owned),
            selected: None,
        }),
    }
}

fn argv(
    spec: &Spec<'_>,
    facts: &Facts,
    has_config: bool,
    mode: Option<&LaunchMode>,
) -> Vec<String> {
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let paths = spec.paths;
    let mut argv = vec![
        spec.launcher.bin.clone(),
        "--settings".into(),
        path(&paths.settings),
    ];
    if has_config {
        argv.extend(["--mcp-config".into(), path(&paths.mcp_config)]);
    }
    argv.extend(lean_args(spec, facts));
    for dir in &spec.facts.extra_dirs {
        argv.extend(["--add-dir".into(), dir.clone()]);
    }
    for (flag, value) in [
        ("--model", &spec.facts.model),
        ("--effort", &spec.facts.effort),
    ] {
        if let Some(value) = value {
            argv.extend([flag.into(), value.clone()]);
        }
    }
    argv.extend(["--messaging-socket-path".into(), path(&facts.socket)]);
    match (spec.facts.permission, mode) {
        (Permission::Bypass, _) => argv.extend(
            [
                "--permission-mode",
                "bypassPermissions",
                "--dangerously-skip-permissions",
            ]
            .map(String::from),
        ),
        (Permission::Selected(_), Some(mode)) => {
            argv.extend(["--permission-mode".into(), mode.effective.clone()]);
        }
        // ST5: the starter's mode rides the command line as well as the file.
        (Permission::Inherit, Some(mode)) if start_mode(spec).is_some() => {
            argv.extend(["--permission-mode".into(), mode.effective.clone()]);
        }
        _ => {}
    }
    if let Some(conversation_id) = spec.resume {
        argv.extend(["--resume".into(), conversation_id.to_owned()]);
        argv.extend(
            spec.launcher
                .fork_session
                .then(|| "--fork-session".to_owned()),
        );
    }
    argv
}

/// The flags only a lean launch takes: its Brief, tools, plugins and switches.
fn lean_args(spec: &Spec<'_>, facts: &Facts) -> Vec<String> {
    let Some(lean) = &spec.lean else {
        return Vec::new();
    };
    let path = |path: &Path| path.to_string_lossy().into_owned();
    let mut argv = vec![
        "--append-system-prompt-file".to_owned(),
        path(&spec.paths.brief),
    ];
    if let Some((with, without)) = profile(spec.role).tools {
        argv.extend([
            "--tools".into(),
            if spec.mcp() { with } else { without }.into(),
        ]);
    }
    if !facts.delivery.skills.is_empty() {
        argv.extend(["--plugin-dir".into(), path(&spec.paths.extras)]);
    }
    for plugin in &facts.delivery.plugins {
        argv.extend(["--plugin-dir".into(), path(plugin)]);
    }
    if facts.delivery.computer_use {
        argv.push(extras::COMPUTER_USE_SWITCH.into());
    }
    if lean.fresh_brief && spec.resume.is_some() {
        argv.extend(["--system-prompt-snapshot", "off"].map(String::from));
    }
    argv
}
