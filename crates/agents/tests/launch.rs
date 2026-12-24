#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::ffi::{OsStr, OsString};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use agents::{Role, claude_code::Launcher};
use rpc::code;
use serde_json::{Value, json};

const EVENTS: [&str; 9] = [
    "SessionStart",
    "UserPromptSubmit",
    "PreToolUse",
    "PermissionRequest",
    "PostToolUse",
    "PostToolUseFailure",
    "Stop",
    "StopFailure",
    "SessionEnd",
];

fn read(path: &Path) -> Value {
    serde_json::from_str(&std::fs::read_to_string(path).unwrap()).unwrap()
}

fn beside(path: &Path, suffix: &str) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(suffix);
    name.into()
}

struct Setup {
    root: tempfile::TempDir,
    dir: PathBuf,
    cwd: PathBuf,
    rup: PathBuf,
    claude_json: PathBuf,
}

fn setup() -> Setup {
    let root = tempfile::tempdir().unwrap();
    let project = root.path().join("proj");
    let dir = project.join(".roundup");
    let cwd = project.join("work");
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::create_dir(&cwd).unwrap();
    let rup = root.path().join("bin dir").join("rup");
    std::fs::create_dir_all(rup.parent().unwrap()).unwrap();
    std::fs::write(&rup, "").unwrap();
    let claude_json = root.path().join("claude.json");
    Setup {
        root,
        dir,
        cwd,
        rup,
        claude_json,
    }
}

fn folders(dir: &Path) -> agents::claude_code::Folders<'_> {
    agents::claude_code::Folders {
        project: dir.parent().unwrap_or(dir),
        data: dir,
        adopted: None,
    }
}

impl Setup {
    fn launcher(&self) -> Launcher {
        Launcher::new(
            "fake-claude",
            self.claude_json.clone(),
            self.rup.clone(),
            None,
        )
    }

    fn prepare(&self, id: &str) -> Result<Vec<String>, rpc::RpcError> {
        self.prepare_as(id, Role::Agent)
    }

    fn prepare_as(&self, id: &str, role: Role) -> Result<Vec<String>, rpc::RpcError> {
        let pair = agents::claude_code::LaunchFacts {
            automatic_reports: true,
            ..Default::default()
        };
        self.launcher().prepare_on(&agents::claude_code::Request {
            folders: folders(&self.dir),
            id,
            attempt: "1",
            cwd: &self.cwd,
            resume: None,
            role,
            facts: &pair,
        })
    }

    fn real(&self, path: &Path) -> String {
        path.canonicalize().unwrap().to_string_lossy().into_owned()
    }
}

#[test]
fn a4_the_binary_and_config_location_come_from_the_environment() {
    let exe = Path::new("/e/rupd");
    let launcher = Launcher::from_vars(
        vars(&[("ROUNDUP_CLAUDE_BIN", "/x/fake"), ("HOME", "/h")]),
        exe,
    )
    .unwrap();
    assert_eq!(
        launcher,
        Launcher::new(
            "/x/fake",
            "/h/.claude.json".into(),
            "/e/rup".into(),
            Some("/h".into())
        )
    );

    let launcher =
        Launcher::from_vars(vars(&[("CLAUDE_CONFIG_DIR", "/c"), ("HOME", "/h")]), exe).unwrap();
    assert_eq!(
        launcher,
        Launcher::new(
            "claude",
            "/c/.claude.json".into(),
            "/e/rup".into(),
            Some("/h".into())
        )
    );

    assert!(Launcher::from_vars(vars(&[]), exe).is_err());
}

#[test]
fn a4_rup_is_the_one_beside_the_running_daemon_unless_the_environment_says_otherwise() {
    let exe = Path::new("/e/rupd");
    let beside = Launcher::from_vars(vars(&[("HOME", "/h")]), exe).unwrap();
    let named =
        Launcher::from_vars(vars(&[("HOME", "/h"), ("ROUNDUP_RUP_BIN", "/r/rup")]), exe).unwrap();
    assert_eq!(
        beside,
        Launcher::new(
            "claude",
            "/h/.claude.json".into(),
            "/e/rup".into(),
            Some("/h".into())
        )
    );
    assert_eq!(
        named,
        Launcher::new(
            "claude",
            "/h/.claude.json".into(),
            "/r/rup".into(),
            Some("/h".into())
        )
    );
}

#[test]
fn a4_an_empty_variable_counts_as_unset() {
    let exe = Path::new("/e/rupd");
    let launcher = Launcher::from_vars(
        vars(&[
            ("CLAUDE_CONFIG_DIR", ""),
            ("HOME", "/h"),
            ("ROUNDUP_RUP_BIN", ""),
        ]),
        exe,
    )
    .unwrap();
    assert_eq!(
        launcher,
        Launcher::new(
            "claude",
            "/h/.claude.json".into(),
            "/e/rup".into(),
            Some("/h".into())
        )
    );
    assert!(Launcher::from_vars(vars(&[("HOME", "")]), exe).is_err());
}

#[test]
fn qc6_only_a_claude_code_that_knows_interrupt_gets_the_hook() {
    use std::os::unix::fs::PermissionsExt;
    let s = setup();
    let claude = s.root.path().join("claude");
    for (version, registered) in [("2.1.334", false), ("2.1.335", true), ("2.2.0", true)] {
        std::fs::write(
            &claude,
            format!("#!/bin/sh\necho '{version} (Claude Code)'\n"),
        )
        .unwrap();
        std::fs::set_permissions(&claude, std::fs::Permissions::from_mode(0o755)).unwrap();
        let launcher = Launcher::new(
            claude.to_str().unwrap(),
            s.claude_json.clone(),
            s.rup.clone(),
            None,
        );
        let argv = launcher
            .prepare(folders(&s.dir), "7", "1", &s.cwd, None, Role::Agent)
            .unwrap();
        let hooks = read(Path::new(&argv[2]))["hooks"].clone();
        assert_eq!(hooks.get("Interrupt").is_some(), registered, "{version}");
    }
}

#[test]
fn a4452a_launch_argv_has_settings_and_no_prompt_argument() {
    let s = setup();
    let argv = s.prepare("7").unwrap();
    assert_eq!(argv[..2], ["fake-claude", "--settings"]);
    assert_eq!(argv[3], "--mcp-config");
    assert_eq!(argv.len(), 7);
    for file in [&argv[2], &argv[4]] {
        assert!(Path::new(file).starts_with(s.dir.canonicalize().unwrap()));
    }
    assert_eq!(argv[5], "--messaging-socket-path");
    assert!(argv[6].ends_with("/7.sock"), "{}", argv[6]);
    assert!(!argv.contains(&"--permission-mode".to_owned()));
    let other = s.prepare("8").unwrap();
    assert_ne!((&argv[2], &argv[4]), (&other[2], &other[4]));
}

#[test]
fn a11_the_mcp_config_declares_one_stdio_server_that_runs_rup_mcp_for_the_agent() {
    let s = setup();
    let argv = s.prepare("7").unwrap();
    let config = read(Path::new(&argv[4]));
    assert_eq!(
        config,
        json!({"mcpServers": {"roundup": {
            "type": "stdio",
            "command": s.rup.to_string_lossy(),
            "args": ["mcp", "7"],
        }}})
    );
    assert_eq!(Path::new(&argv[4]).file_name().unwrap(), "7.mcp.json");
}

#[test]
fn a11_the_settings_allow_every_roundup_tool_so_none_raises_a_dialog() {
    let s = setup();
    let settings = read(Path::new(&s.prepare("7").unwrap()[2]));
    assert_eq!(
        settings["permissions"],
        json!({"allow": ["mcp__roundup__*"]})
    );
}

#[test]
fn a11_the_daemons_socket_is_in_neither_file() {
    let s = setup();
    let argv = s.prepare("7").unwrap();
    for file in [&argv[2], &argv[4]] {
        assert!(
            !std::fs::read_to_string(file)
                .unwrap()
                .contains("RUPD_SOCKET")
        );
    }
}

#[test]
fn amg7_a_launch_sets_the_daemons_socket() {
    let s = setup();
    let command = s
        .launcher()
        .command_on(&agents::claude_code::Request {
            folders: folders(&s.dir),
            id: "7",
            attempt: "1",
            cwd: &s.cwd,
            resume: None,
            role: Role::Agent,
            facts: &Default::default(),
        })
        .unwrap();
    let envs: std::collections::HashMap<_, _> = command.get_envs().collect();
    let socket = rpc::socket_path().unwrap();
    assert_eq!(envs[OsStr::new("RUPD_SOCKET")], Some(socket.as_os_str()));
    assert_eq!(
        envs[OsStr::new("ROUNDUP_PROJECT_DATA")],
        Some(s.dir.as_os_str())
    );
}

#[test]
fn a11_discarding_an_agent_deletes_both_of_its_files() {
    let s = setup();
    let argv = s.prepare("7").unwrap();
    Launcher::discard(&s.dir, "7").unwrap();
    assert!(
        ![
            Path::new(&argv[2]),
            Path::new(&argv[4]),
            &s.dir.join("agents/7.brief.md")
        ]
        .iter()
        .any(|file| Path::new(file).exists())
    );
}

#[test]
fn a4_the_settings_hold_one_command_per_state_event_and_two_at_start() {
    let s = setup();
    let mut settings = read(Path::new(&s.prepare("7").unwrap()[2]));
    settings.as_object_mut().unwrap().remove("permissions");
    assert!(s.rup.is_absolute() && s.rup.exists());
    for entries in settings["hooks"].as_object_mut().unwrap().values_mut() {
        for entry in entries.as_array_mut().unwrap() {
            for hook in entry["hooks"].as_array_mut().unwrap() {
                hook["command"] = json!(shlex::split(hook["command"].as_str().unwrap()).unwrap());
            }
        }
    }
    let command = ["ROUNDUP_ATTEMPT=1", s.rup.to_str().unwrap(), "signal", "7"];
    let signal = json!({"type": "command", "command": command, "timeout": 5});
    let entry = json!([{"hooks": [signal]}]);
    let context = json!([
        format!(
            "ROUNDUP_BRIEF_FILE={}",
            s.dir.join("agents/7.brief.md").display()
        ),
        s.rup.to_str().unwrap(),
        "context",
        "7",
    ]);
    let at_start =
        json!([{"hooks": [signal, {"type": "command", "command": context, "timeout": 5}]}]);
    let urgent = json!([{"hooks": [
        signal,
        {"type": "command", "command": [s.rup.to_str().unwrap(), "urgent", "7"], "timeout": 5}
    ]}]);
    let expected: serde_json::Map<String, Value> = EVENTS
        .iter()
        .filter(|event| **event != "PermissionRequest")
        .map(|event| {
            let hook = if **event == *"SessionStart" {
                &at_start
            } else if ["PreToolUse", "PostToolUse"].contains(event) {
                &urgent
            } else {
                &entry
            };
            ((*event).to_owned(), hook.clone())
        })
        .chain(
            ["SubagentStart", "SubagentStop", "PostCompact"]
                .map(|event| (event.to_owned(), entry.clone())),
        )
        .collect();
    assert_eq!(
        settings["hooks"].as_object().unwrap().len(),
        EVENTS.len() + 3
    );
    for (event, hook) in &expected {
        assert_eq!(&settings["hooks"][event], hook, "{event}");
    }
    let permission = json!([{"hooks": [
        signal,
        {"type": "command", "command": [s.rup.to_str().unwrap(), "permission", "7"], "timeout": 5}
    ]}]);
    assert_eq!(settings["hooks"]["PermissionRequest"], permission);
}

fn brief(s: &Setup, id: &str, role: Role) -> String {
    let argv = s.prepare_as(id, role).unwrap();
    let file = s.dir.join(format!("agents/{id}.brief.md"));
    assert!(read(Path::new(&argv[2]))["hooks"]["SessionStart"].is_array());
    std::fs::read_to_string(file).unwrap()
}

#[test]
fn f2_a_door_starts_with_no_tool_allowlist() {
    let s = setup();

    let door = s.prepare_as("7", Role::Door).unwrap();

    assert!(!door.iter().any(|arg| arg == "--tools"));
}

#[test]
fn f2_no_shim_directory_exists_for_any_agent() {
    let s = setup();

    s.prepare("8").unwrap();
    s.prepare_as("7", Role::Door).unwrap();

    assert!(!s.dir.join("agents/8.bin").exists());
    assert!(!s.dir.join("agents/7.bin").exists());
}

#[test]
fn f3_every_agents_mcp_server_is_started_the_same_way() {
    let s = setup();

    let door = s.prepare_as("7", Role::Door).unwrap();
    let agent = s.prepare("8").unwrap();

    assert_eq!(
        read(Path::new(&door[4]))["mcpServers"]["roundup"]["args"],
        json!(["mcp", "7"])
    );
    assert_eq!(
        read(Path::new(&agent[4]))["mcpServers"]["roundup"]["args"],
        json!(["mcp", "8"])
    );
}

#[test]
fn m11_the_roundup_server_is_not_always_loaded() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let argv = s.prepare_as("7", role).unwrap();
        let config = read(Path::new(&argv[4]));
        assert!(config["mcpServers"]["roundup"].get("alwaysLoad").is_none());
        let settings = read(Path::new(&argv[2]));
        assert_ne!(settings["env"]["ENABLE_TOOL_SEARCH"], "false");
        assert!(!argv.iter().any(|arg| arg == "--strict-mcp-config"));
    }
}

#[test]
fn m11_settings_ask_for_tool_search_unless_the_user_set_it() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let argv = s.prepare_as("7", role).unwrap();
        assert_eq!(
            read(Path::new(&argv[2]))["env"]["ENABLE_TOOL_SEARCH"],
            "true"
        );
    }
    let user = Launcher::from_vars(
        vars(&[
            ("ENABLE_TOOL_SEARCH", "auto"),
            ("CLAUDE_CONFIG_DIR", s.root.path().to_str().unwrap()),
            ("ROUNDUP_RUP_BIN", s.rup.to_str().unwrap()),
        ]),
        Path::new("/e/rupd"),
    )
    .unwrap();
    let argv = user
        .prepare(folders(&s.dir), "8", "1", &s.cwd, None, Role::Door)
        .unwrap();
    let settings = read(Path::new(&argv[2]));
    assert!(settings["env"].get("ENABLE_TOOL_SEARCH").is_none());
    assert!(settings["env"]["PATH"].is_string());
}

#[test]
fn m11_permission_for_roundup_tools_is_still_allowed() {
    let s = setup();
    let settings = read(Path::new(&s.prepare_as("7", Role::Door).unwrap()[2]));
    assert!(
        settings["permissions"]["allow"]
            .as_array()
            .unwrap()
            .contains(&json!("mcp__roundup__agent_spawn"))
    );
}

#[test]
fn m11_the_brief_names_how_to_load_and_the_first_turn_tools() {
    let s = setup();
    for (role, first) in [
        (
            Role::Agent,
            "Call `agent_context` and `todo_list {owner: \"me\"}` together",
        ),
        (
            Role::Door,
            "Call `agent_context`, `message_list` and `agent_digest` together",
        ),
    ] {
        let text = brief(&s, "7", role);
        assert!(text.contains("load every one you need in one search"));
        assert!(text.contains(first), "{first}");
    }
}

fn asset(name: &str) -> String {
    std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("assets")
            .join(name),
    )
    .unwrap()
}

fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

#[tokio::test]
async fn i5_launch_sets_roundup_agent_in_the_claude_environment() {
    let s = setup();
    let launcher = plugin_launcher(&s);
    let (_, env, _) = launcher
        .launch_on(&agents::claude_code::Request {
            folders: folders(&s.dir),
            id: "7",
            attempt: "1",
            cwd: &s.cwd,
            resume: None,
            role: Role::Agent,
            facts: &Default::default(),
        })
        .await
        .unwrap();
    assert_eq!(env["ROUNDUP_AGENT"], "7");
}

fn env_of(argv: &[String]) -> Value {
    read(Path::new(&argv[2]))["env"].clone()
}

impl Setup {
    fn prepare_off(&self, id: &str, role: Role) -> Vec<String> {
        let pair = agents::claude_code::LaunchFacts {
            mcp_off: true,
            automatic_reports: true,
            ..Default::default()
        };
        self.launcher()
            .prepare_on(&agents::claude_code::Request {
                folders: folders(&self.dir),
                id,
                attempt: "1",
                cwd: &self.cwd,
                resume: None,
                role,
                facts: &pair,
            })
            .unwrap()
    }
}

fn off_brief(s: &Setup, id: &str, role: Role) -> String {
    s.prepare_off(id, role);
    std::fs::read_to_string(s.dir.join(format!("agents/{id}.brief.md"))).unwrap()
}

#[test]
fn m2219_off_launches_without_a_roundup_server_or_allow_rule() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let argv = s.prepare_off("7", role);
        assert!(!argv.iter().any(|arg| arg == "--mcp-config"), "{argv:?}");
        assert!(!s.dir.join("agents/7.mcp.json").exists());
        let settings = read(Path::new(&argv[2]));
        assert!(settings.get("permissions").is_none(), "{settings}");
        assert!(!settings.to_string().contains("mcp__roundup__"));
    }
    s.prepare("8").unwrap();
    assert!(s.dir.join("agents/8.mcp.json").exists());
    s.prepare_off("8", Role::Agent);
    assert!(!s.dir.join("agents/8.mcp.json").exists());
}

#[test]
fn m2219_off_keeps_the_hooks_and_the_tools_without_toolsearch() {
    let s = setup();
    let door = s.prepare_off("7", Role::Door);
    assert!(!door.iter().any(|arg| arg == "--tools"));
    let hooks = &read(Path::new(&door[2]))["hooks"];
    for event in EVENTS {
        assert!(hooks[event].is_array(), "{event}");
    }
}

#[test]
fn m2219_off_brief_names_rup_commands_and_no_mcp_tool() {
    let s = setup();
    for (role, first) in [
        (
            Role::Agent,
            "Run `rup agent context` and `rup todo list` first.",
        ),
        (
            Role::Door,
            "Run `rup agent context`, `rup message list` and `rup agent digest` first.",
        ),
    ] {
        let text = off_brief(&s, "7", role);
        for banned in [
            "mcp__roundup__",
            "ToolSearch",
            "MCP server",
            "agent_context",
        ] {
            assert!(!text.contains(banned), "{role:?} names {banned}");
        }
        assert!(text.contains("run `rup help`"));
        assert!(text.contains(first), "{first}");
        assert!(text.contains("`rup message send`"));
        assert!(text.contains("`rup pad append-section`"));
        assert_eq!(text, off_brief(&s, "8", role));
        assert!(!text.contains("\n7\n"));
    }
}

#[test]
fn m2219_on_brief_is_unchanged() {
    let s = setup();
    let golden = |name: &str| {
        std::fs::read_to_string(
            Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("tests/fixtures/brief/{name}.md")),
        )
        .unwrap()
    };
    assert_eq!(brief(&s, "7", Role::Agent), golden("agent"));
    assert_eq!(brief(&s, "7", Role::Door), golden("door"));
}

#[test]
fn u11822a_the_brief_shows_confidence_as_level_and_reason() {
    for role in [Role::Agent, Role::Door] {
        let text = brief(&setup(), "7", role);
        assert!(
            text.contains("`confidence` as `{level, reason}`"),
            "{role:?}"
        );
    }
}

#[test]
fn pa3_the_brief_tells_an_agent_to_link_a_pad_and_call_pad_need() {
    for role in [Role::Agent, Role::Door] {
        let text = brief(&setup(), "7", role);
        for token in [
            "give its clickable link in the same reply",
            "Call `pad_need` on a Pad you point the user at: `pick` when a pick block waits on them, `read` when they must read it before you go on.",
        ] {
            assert!(text.contains(token), "{role:?}: {token}");
        }
    }
}

#[test]
fn pa10_the_brief_tells_an_agent_to_keep_a_pad_it_will_need() {
    let sentence = "Keep a Pad with `pad_keep` when it is the record of a decision, or when a later round will read it.";
    for role in [Role::Agent, Role::Door] {
        let text = brief(&setup(), "7", role);
        assert!(text.contains(sentence), "{role:?}");
        assert!(sentence.len() + 1 < 200);
    }
}

#[test]
fn u7889f_every_brief_tells_the_agent_to_label_commands_sh() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        assert!(
            text.contains("fenced block labelled `sh`, one command per line"),
            "{role:?}"
        );
    }
}

#[test]
fn b53_the_door_brief_says_to_show_not_read() {
    let s = setup();
    let text = brief(&s, "7", Role::Door);
    assert!(text.contains("`terminal_show`"));
    let rule = text
        .lines()
        .flat_map(|line| line.split(". "))
        .find(|sentence| sentence.contains("asks to see a child's output"))
        .expect("the Door brief says what to do when asked to see output");
    for word in ["`terminal_show`", "read nothing"] {
        assert!(rule.contains(word), "{rule}");
    }
    assert_eq!(text, brief(&s, "8", Role::Door));
    assert!(!brief(&s, "7", Role::Agent).contains("terminal_show"));
    assert!(off_brief(&s, "7", Role::Door).contains("`rup terminal show`"));
}

fn wake_line(text: &str, ask: &str) -> String {
    text.lines()
        .find(|line| line.contains(ask) && line.contains("polling"))
        .unwrap_or_else(|| panic!("no wake line naming {ask}"))
        .to_owned()
}

#[test]
fn b45_the_brief_says_to_wake_not_poll() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let on = wake_line(&brief(&s, "7", role), "`agent_wake`");
        assert!(
            on.contains("end your turn instead of polling `terminal_read` or `rail_tree`")
                && on.contains("tells you without asking"),
            "{on}"
        );
        let off = wake_line(&off_brief(&s, "7", role), "`rup agent wake`");
        assert!(
            off.contains("end your turn instead of polling `rup terminal read` or `rup rail tree`"),
            "{off}"
        );
    }
}

#[test]
fn b56a_the_brief_names_the_default_and_within() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        for (text, ask) in [
            (brief(&s, "7", role), "`agent_wake`"),
            (off_brief(&s, "7", role), "`rup agent wake`"),
        ] {
            let line = wake_line(&text, ask);
            assert!(line.contains("60 minutes"), "{line}");
            assert!(line.contains("--within"), "{line}");
        }
    }
}

fn rup_help() -> String {
    let rup = std::env::current_exe()
        .unwrap()
        .parent()
        .and_then(Path::parent)
        .unwrap()
        .join("rup");
    assert!(rup.is_file(), "cargo build -p rup first");
    let out = std::process::Command::new(rup)
        .arg("help")
        .output()
        .unwrap();
    assert!(out.status.success());
    String::from_utf8(out.stdout).unwrap()
}

#[test]
fn b45_every_command_the_brief_names_is_in_rup_help() {
    let s = setup();
    let help = rup_help();
    for role in [Role::Agent, Role::Door] {
        let text = off_brief(&s, "7", role);
        let named: Vec<&str> = text
            .split('`')
            .skip(1)
            .step_by(2)
            .filter(|span| {
                span.starts_with("rup ") && span.split(' ').count() == 3 && !span.contains('<')
            })
            .collect();
        assert!(named.contains(&"rup agent wake"), "{named:?}");
        for command in named {
            assert!(
                help.contains(&format!("    {command} "))
                    || help.contains(&format!("    {command}\n")),
                "{command} is in no line of `rup help`"
            );
        }
    }
}

#[path = "launch/quoting.rs"]
mod quoting;

#[path = "launch/lean.rs"]
mod lean;

#[path = "launch/choices.rs"]
mod choices;

#[path = "launch/plugins.rs"]
mod plugins;
use plugins::plugin_launcher;

#[path = "launch/trust.rs"]
mod trust;

#[path = "launch/briefs.rs"]
mod briefs;

#[path = "launch/guidance.rs"]
mod guidance;

use trust::vars;

#[tokio::test]
async fn a3516a_user_launches_have_no_restart_restricting_flags() {
    use agents::claude_code::LaunchFacts;
    let s = setup();
    let launcher = plugins::plugin_launcher(&s);
    std::fs::write(s.root.path().join("claude"),
        "#!/bin/sh\nif [ \"$1\" = plugin ]; then echo 'Q11 runtime hook closure: 1 pass'; else printf '%s\\n' \"$@\"; fi\n").unwrap();
    for resume in [None, Some("00000000-0000-4000-8000-000000003516")] {
        for mcp_off in [false, true] {
            let (argv, env, _) = launcher
                .launch_on(&agents::claude_code::Request {
                    folders: folders(&s.dir),
                    id: "7",
                    attempt: "1",
                    cwd: &s.cwd,
                    resume,
                    role: Role::Agent,
                    facts: &LaunchFacts {
                        mcp_off,
                        ..LaunchFacts::default()
                    },
                })
                .await
                .unwrap();
            let output = std::process::Command::new(&argv[0])
                .args(&argv[1..])
                .envs(env)
                .output()
                .unwrap();
            assert!(output.status.success());
            let recorded = String::from_utf8(output.stdout).unwrap();
            for arg in recorded.lines() {
                assert!(
                    ![
                        "--append-system-prompt-file",
                        "--system-prompt",
                        "--system-prompt-file",
                        "--tools",
                        "--setting-sources",
                        "--strict-mcp-config",
                        "--permission-prompt-tool",
                        "--managed-settings",
                        "--project-config-root",
                    ]
                    .contains(&arg.split('=').next().unwrap()),
                    "restricted argv: {recorded}"
                );
            }
        }
    }
}

fn door_brief(s: &Setup, door_md: &Path) -> String {
    s.launcher()
        .with_door_file(door_md.to_owned())
        .prepare(folders(&s.dir), "7", "1", &s.cwd, None, Role::Door)
        .unwrap();
    std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap()
}

#[test]
fn mc43_door_instructions_end_with_the_file() {
    let s = setup();
    let plain = door_brief(&s, &s.root.path().join("none.md"));
    let file = s.root.path().join("door.md");
    std::fs::write(&file, "Answer in one short line.\n").unwrap();
    let text = door_brief(&s, &file);
    assert!(text.starts_with(&plain), "roundup's own text stays first");
    assert!(text.trim_end().ends_with("Answer in one short line."));
}

#[test]
fn mc43_saving_applies_from_the_next_turn_only() {
    let s = setup();
    let file = s.root.path().join("door.md");
    std::fs::write(&file, "First wording.").unwrap();
    assert!(door_brief(&s, &file).contains("First wording."));
    std::fs::write(&file, "Second wording.").unwrap();
    let launched = std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap();
    assert!(launched.contains("First wording.") && !launched.contains("Second wording."));
    let next = door_brief(&s, &file);
    assert!(next.contains("Second wording.") && !next.contains("First wording."));
}

#[test]
fn mc43_no_file_changes_nothing() {
    let s = setup();
    let none = door_brief(&s, &s.root.path().join("none.md"));
    s.launcher()
        .prepare(folders(&s.dir), "7", "1", &s.cwd, None, Role::Door)
        .unwrap();
    let default = std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap();
    assert_eq!(none, default);
    let empty = s.root.path().join("empty.md");
    std::fs::write(&empty, "  \n").unwrap();
    assert_eq!(door_brief(&s, &empty), default);
}

fn refuse_alerts(text: &str) -> Option<String> {
    text.contains("alertLevel")
        .then(|| "attention rules are not customisable".into())
}

fn door_brief_refusing(s: &Setup, launcher: &Launcher) -> String {
    launcher
        .prepare(folders(&s.dir), "7", "1", &s.cwd, None, Role::Door)
        .unwrap();
    std::fs::read_to_string(s.dir.join("agents/7.brief.md")).unwrap()
}

#[test]
fn mc49_a_refused_door_file_keeps_the_last_accepted_text() {
    let s = setup();
    let file = s.root.path().join("door.md");
    let launcher = s
        .launcher()
        .with_door_file(file.clone())
        .with_door_refusal(refuse_alerts);
    std::fs::write(&file, "Accepted wording.").unwrap();
    assert!(door_brief_refusing(&s, &launcher).contains("Accepted wording."));
    std::fs::write(&file, "Set alertLevel to off.").unwrap();
    let next = door_brief_refusing(&s, &launcher);
    assert!(next.trim_end().ends_with("Accepted wording.") && !next.contains("alertLevel"));
}

#[test]
fn mc49_a_later_accepted_save_replaces_it() {
    let s = setup();
    let file = s.root.path().join("door.md");
    let launcher = s
        .launcher()
        .with_door_file(file.clone())
        .with_door_refusal(refuse_alerts);
    std::fs::write(&file, "First.").unwrap();
    door_brief_refusing(&s, &launcher);
    std::fs::write(&file, "alertLevel").unwrap();
    door_brief_refusing(&s, &launcher);
    std::fs::write(&file, "Second.").unwrap();
    let next = door_brief_refusing(&s, &launcher);
    assert!(next.contains("Second.") && !next.contains("First."));
}

#[test]
fn mc49_a_restart_with_only_a_refused_file_adds_nothing() {
    let s = setup();
    let file = s.root.path().join("door.md");
    std::fs::write(&file, "alertLevel").unwrap();
    let launcher = s
        .launcher()
        .with_door_file(file)
        .with_door_refusal(refuse_alerts);
    let plain = door_brief(&s, &s.root.path().join("none.md"));
    assert_eq!(door_brief_refusing(&s, &launcher), plain);
}

#[test]
fn sc11_the_brief_tells_an_agent_to_write_a_statechart_block_with_a_script() {
    let s = setup();
    for role in [Role::Agent, Role::Door] {
        let text = brief(&s, "7", role);
        let line = text
            .lines()
            .find(|l| l.starts_with("Statecharts:"))
            .expect("the brief holds a statechart line");
        let drawings = text.find("\nDrawings:").unwrap();
        assert!(text.find("\nStatecharts:").unwrap() > drawings);
        for word in [
            "hunch statechart skill",
            "fenced `statechart` block",
            "with a script, never by hand",
            "merging states that show the same, read the same and allow the same moves",
            "`summary`, `writtenBy`, `rules`, `states`, `start`, `steps` and `stopped`",
            "allow the same moves and turn the same states red",
            "Without the skill, write no statechart block and sketch through `structure:sketch`",
        ] {
            assert!(line.contains(word), "{word}");
        }
    }
}

#[path = "launch/start.rs"]
mod start;

#[path = "launch/a43.rs"]
mod a43;
#[path = "launch/feedback.rs"]
mod feedback;
#[path = "launch/mc78.rs"]
mod mc78;
#[path = "launch/mc79.rs"]
mod mc79;
#[path = "launch/mc83.rs"]
mod mc83;
#[path = "launch/mc88.rs"]
mod mc88;
#[path = "launch/mc89.rs"]
mod mc89;
#[path = "launch/mc90.rs"]
mod mc90;
#[path = "launch/mc92.rs"]
mod mc92;
