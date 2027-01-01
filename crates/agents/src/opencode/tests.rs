use super::*;
use crate::claude_code::Permission;
use crate::opencode::launch::{Request, launch_with};
use crate::{AgentAdapter, Folded, Observation, Role, brief};
use contracts::agent::PermissionMode;
use contracts::{Kind, Status};
use rpc::code;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

fn status(kind: Kind) -> Status {
    Status {
        kind,
        label: format!("{kind:?}"),
        since: 0,
        finished: "0".into(),
        waiting: None,
    }
}

fn kind(folded: &Folded) -> Option<Kind> {
    folded.changed.as_ref().map(|status| status.kind)
}

fn fold() -> (Box<dyn AgentAdapter + Send>, Arc<AtomicI64>) {
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    (starting(move || clock.load(Ordering::SeqCst)).0, now)
}

#[test]
fn oa3_the_program_status_gives_the_kind() {
    let (mut adapter, _) = fold();
    let (adapter, view) = {
        let folded = adapter.observe(Observation::Program {
            status: status(Kind::Idle),
            blocked: None,
        });
        assert_eq!(kind(&folded), Some(Kind::Idle));
        (adapter, folded.view)
    };
    assert!(!view.status_source.is_hooked());
    drop(adapter);
}

#[test]
fn oa3_exit_and_stop_fold_as_every_engine_does() {
    let (mut exited, _) = fold();
    assert_eq!(
        kind(&exited.observe(Observation::Exit { code: Some(0) })),
        Some(Kind::Done)
    );
    let (mut failed, _) = fold();
    let folded = failed.observe(Observation::Exit { code: Some(3) });
    assert_eq!(folded.changed.map(|s| s.label), Some("exited 3".into()));
    let (mut stopped, _) = fold();
    assert_eq!(
        kind(&stopped.observe(Observation::Stopped)),
        Some(Kind::Done)
    );
    assert!(
        stopped
            .observe(Observation::Exit { code: Some(1) })
            .changed
            .is_none()
    );
    assert!(
        stopped
            .observe(Observation::Program {
                status: status(Kind::Idle),
                blocked: None
            })
            .changed
            .is_none()
    );
}

#[test]
fn oa3_a_delivery_starts_a_turn_only_from_idle() {
    let (mut adapter, _) = fold();
    assert!(adapter.observe(Observation::Delivered).changed.is_none());
    adapter.observe(Observation::Program {
        status: status(Kind::Idle),
        blocked: None,
    });
    assert_eq!(
        kind(&adapter.observe(Observation::Delivered)),
        Some(Kind::Working)
    );
    assert!(adapter.observe(Observation::Delivered).changed.is_none());
}

#[test]
fn oa3_signals_titles_ticks_and_snapshots_fold_nothing() {
    let (mut adapter, _) = fold();
    adapter.observe(Observation::Program {
        status: status(Kind::Idle),
        blocked: None,
    });
    for observation in [
        Observation::Signal(serde_json::json!({"hook_event_name": "UserPromptSubmit"})),
        Observation::Title("◐ working".into()),
        Observation::Tick,
        Observation::Processes {
            root: 1,
            table: Ok(Vec::new()),
        },
        Observation::Interrupted,
        Observation::Judged {
            turn: "t".into(),
            started: 0,
            question: "q".into(),
        },
    ] {
        assert!(adapter.observe(observation).changed.is_none());
    }
    let view = adapter.observe(Observation::Tick).view;
    assert!(view.next_due.is_none() && !view.needs_snapshot && view.commands_asked);
}

#[test]
fn oa3_a_reopen_restores_the_saved_status_and_keeps_the_finish_count() {
    let (mut adapter, _) = fold();
    adapter.observe(Observation::Finished(4));
    let folded = adapter.observe(Observation::Restored(status(Kind::Idle)));
    assert!(folded.changed.is_none());
    assert_eq!(
        folded.view.status.as_ref().map(|s| s.kind),
        Some(Kind::Idle)
    );
    assert_eq!(folded.view.finished, 4);
    assert_eq!(folded.view.status.map(|s| s.finished), Some("4".into()));
}

#[test]
fn oa3_the_finish_count_survives_and_a_working_turn_counts_once() {
    let (mut adapter, _) = fold();
    adapter.observe(Observation::Finished(2));
    adapter.observe(Observation::Program {
        status: status(Kind::Working),
        blocked: None,
    });
    adapter.observe(Observation::Program {
        status: status(Kind::Working),
        blocked: None,
    });
    let folded = adapter.observe(Observation::Program {
        status: status(Kind::Idle),
        blocked: None,
    });
    assert_eq!(folded.view.finished, 3);
    let folded = adapter.observe(Observation::Program {
        status: status(Kind::Idle),
        blocked: None,
    });
    assert_eq!(folded.view.finished, 3);
}

#[test]
fn oa3_a_failed_save_is_final() {
    let (mut adapter, _) = fold();
    let folded = adapter.observe(Observation::Failed("cannot save".into()));
    assert_eq!(kind(&folded), Some(Kind::Error));
    assert!(folded.view.ended);
    for observation in [
        Observation::Exit { code: Some(0) },
        Observation::Stopped,
        Observation::Program {
            status: status(Kind::Idle),
            blocked: None,
        },
    ] {
        assert!(adapter.observe(observation).changed.is_none());
    }
}

struct Fixture {
    _tmp: tempfile::TempDir,
    data: PathBuf,
    cwd: PathBuf,
    rup: PathBuf,
    bin: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let (data, cwd) = (root.join("data"), root.join("work"));
    std::fs::create_dir_all(&data).unwrap();
    std::fs::create_dir_all(&cwd).unwrap();
    let (rup, bin) = (root.join("rup"), root.join("opencode"));
    for file in [&rup, &bin] {
        std::fs::write(file, "#!/bin/sh\necho opencode v2.5.1\n").unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    Fixture {
        _tmp: tmp,
        data,
        cwd,
        rup,
        bin,
    }
}

impl Fixture {
    fn request(&self) -> Request<'_> {
        Request {
            data: &self.data,
            id: "7",
            attempt: "1",
            cwd: &self.cwd,
            prompt: None,
            model: None,
            mcp: true,
            reports: true,
            role: Role::Agent,
            rup: &self.rup,
            resume: None,
            permission: Permission::Inherit,
            machine: None,
        }
    }

    fn var(&self) -> impl Fn(&str) -> Option<OsString> + use<> {
        let bin = self.bin.clone();
        let temp = self.data.parent().unwrap().to_owned();
        move |name| match name {
            "ROUNDUP_OPENCODE_BIN" => Some(bin.clone().into()),
            "PATH" => Some("/usr/bin".into()),
            "TMPDIR" => Some(temp.clone().into()),
            _ => None,
        }
    }

    fn config(&self, request: &Request<'_>) -> serde_json::Value {
        let (_, env) = launch_with(self.var(), request).unwrap();
        serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap()
    }
}

#[test]
fn oa2_a_start_carries_its_inline_config_agent_id_and_path() {
    let fx = fixture();
    let (argv, env) = launch_with(fx.var(), &fx.request()).unwrap();
    assert_eq!(
        argv,
        [
            fx.bin.to_string_lossy(),
            fx.cwd.to_string_lossy(),
            "--standalone".into()
        ]
    );
    assert_eq!(
        fx.config(&fx.request())["plugin"],
        serde_json::json!([
            fx.data.join("agents/7.opencode").to_string_lossy(),
            fx.data.join("agents/7.opencode/moo").to_string_lossy()
        ])
    );
    assert_eq!(env["ROUNDUP_AGENT_ID"], "7");
    assert_eq!(
        env["PATH"],
        format!("{}:/usr/bin", fx.rup.parent().unwrap().display())
    );
}

#[test]
fn oa2_a_launch_never_hides_the_users_global_config_dir() {
    let fx = fixture();
    let (_, env) = launch_with(fx.var(), &fx.request()).unwrap();
    for name in ["OPENCODE_CONFIG_DIR", "XDG_CONFIG_HOME", "HOME"] {
        assert!(
            !env.contains_key(name),
            "{name} would move OpenCode off the user's config dir"
        );
    }
    assert!(env.contains_key("OPENCODE_CONFIG_CONTENT"));
}

#[test]
fn amg7_a_opencode_launch_marks_the_agent_with_the_daemons_socket() {
    let fx = fixture();
    let (_, env) = launch_with(fx.var(), &fx.request()).unwrap();
    assert_eq!(env["ROUNDUP_AGENT"], "7");
    assert_eq!(env["ROUNDUP_PROJECT_DATA"], fx.data.to_string_lossy());
    assert_eq!(
        env["RUPD_SOCKET"],
        rpc::socket_path().unwrap().to_string_lossy()
    );
}

#[test]
fn oa2_the_opening_prompt_rides_the_argv() {
    let fx = fixture();
    let request = Request {
        prompt: Some("fix the bug"),
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &request).unwrap();
    assert_eq!(argv[3..], ["--prompt", "fix the bug"]);
}

#[test]
fn oa8_a_two_x_binary_gets_standalone_and_a_one_x_binary_does_not() {
    let fx = fixture();
    let request = Request {
        prompt: Some("hi"),
        ..fx.request()
    };
    let argv = |output: &str| {
        std::fs::write(&fx.bin, format!("#!/bin/sh\n{output}\n")).unwrap();
        launch_with(fx.var(), &request).unwrap().0[2..].to_vec()
    };
    assert_eq!(
        argv("echo opencode v2.5.1"),
        ["--standalone", "--prompt", "hi"]
    );
    for one_x in ["echo opencode v1.16.2", "echo nonsense", "exit 1"] {
        assert_eq!(argv(one_x), ["--prompt", "hi"], "{one_x}");
    }
}

#[test]
fn oa2_a_machine_start_is_refused_loudly() {
    let fx = fixture();
    let request = Request {
        machine: Some("box"),
        ..fx.request()
    };
    let err = launch_with(fx.var(), &request).unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert!(err.message.contains("box"), "{}", err.message);
    assert!(!fx.data.join("agents").exists());
}

#[test]
fn oa10_launch_passes_session_flag_and_refuses_bad_ids() {
    let fx = fixture();
    for bad in ["", "not_ses", "--evil", "ses_bad space"] {
        let request = Request {
            resume: Some(bad),
            ..fx.request()
        };
        let err = launch_with(fx.var(), &request).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS, "{bad:?}");
        assert!(!fx.data.join("agents").exists(), "{bad:?}");
    }
    let request = Request {
        resume: Some("ses_abc123"),
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &request).unwrap();
    assert_eq!(argv[2..], ["--standalone", "--session", "ses_abc123"]);
    let plugin = std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap();
    assert!(plugin.contains("sessionID: event?.sessionID"));
}

#[test]
fn oa11_each_permission_mode_sets_its_opencode_config_and_flags() {
    let fx = fixture();
    let run = |permission: Permission| {
        let request = Request {
            permission,
            ..fx.request()
        };
        let (argv, env) = launch_with(fx.var(), &request).unwrap();
        let config: serde_json::Value =
            serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        (argv[2..].to_vec(), config)
    };
    let (argv, config) = run(Permission::Bypass);
    assert_eq!(argv, ["--standalone"]);
    assert_eq!(config["permission"], "allow");
    assert!(config.get("default_agent").is_none());

    let (argv, config) = run(Permission::Selected(PermissionMode::Auto));
    assert_eq!(argv, ["--standalone", "--auto"]);
    assert!(config.get("permission").is_none());

    let (argv, config) = run(Permission::Selected(PermissionMode::AcceptEdits));
    assert_eq!(argv, ["--standalone"]);
    assert_eq!(config["permission"], serde_json::json!({"edit": "allow"}));

    let (argv, config) = run(Permission::Selected(PermissionMode::Plan));
    assert_eq!(argv, ["--standalone"]);
    assert_eq!(config["default_agent"], "plan");
    assert!(config.get("permission").is_none());

    for unchanged in [
        Permission::Selected(PermissionMode::Default),
        Permission::Inherit,
    ] {
        let (argv, config) = run(unchanged);
        assert_eq!(argv, ["--standalone"]);
        assert!(config.get("permission").is_none());
        assert!(config.get("default_agent").is_none());
    }

    std::fs::write(&fx.bin, "#!/bin/sh\necho opencode v1.16.2\n").unwrap();
    let (argv, config) = run(Permission::Selected(PermissionMode::Auto));
    assert!(argv.is_empty(), "{argv:?}");
    assert!(config.get("permission").is_none());
    let (argv, config) = run(Permission::Bypass);
    assert!(argv.is_empty(), "{argv:?}");
    assert_eq!(config["permission"], "allow");
}

#[test]
fn oa2_the_model_reaches_the_config_and_mcp_off_leaves_no_mcp() {
    let fx = fixture();
    let request = Request {
        model: Some("anthropic/claude-sonnet-4"),
        ..fx.request()
    };
    launch_with(fx.var(), &request).unwrap();
    let config = fx.config(&request);
    assert_eq!(config["model"], "anthropic/claude-sonnet-4");
    let server = &config["mcp"]["servers"]["roundup"];
    assert_eq!(server["type"], "local");
    assert_eq!(server["enabled"], true);
    assert_eq!(
        server["command"],
        serde_json::json!([fx.rup.to_string_lossy(), "mcp", "7"])
    );
    let off = Request {
        mcp: false,
        reports: true,
        ..request
    };
    launch_with(fx.var(), &off).unwrap();
    assert!(fx.config(&off).get("mcp").is_none());
}

#[test]
fn oa5_the_launch_config_leaves_opencode_no_background_of_its_own() {
    let fx = fixture();
    let bare = Request {
        model: None,
        mcp: false,
        reports: true,
        ..fx.request()
    };
    assert_eq!(fx.config(&bare)["theme"], "system");
    let full = Request {
        model: Some("anthropic/claude-sonnet-4"),
        mcp: true,
        reports: true,
        ..bare
    };
    assert_eq!(fx.config(&full)["theme"], "system");
}

#[test]
fn oa2_a_symlinked_agents_folder_or_config_dir_is_refused() {
    let fx = fixture();
    let elsewhere = fx.data.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::os::unix::fs::symlink(&elsewhere, fx.data.join("agents")).unwrap();
    let err = launch_with(fx.var(), &fx.request()).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
    std::fs::remove_file(fx.data.join("agents")).unwrap();
    std::fs::create_dir_all(fx.data.join("agents")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, fx.data.join("agents/7.opencode")).unwrap();
    let err = launch_with(fx.var(), &fx.request()).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
}

#[test]
fn oa2_an_id_that_is_not_a_node_and_a_missing_binary_are_refused() {
    let fx = fixture();
    for id in ["../7", "07", "x"] {
        let err = launch_with(fx.var(), &Request { id, ..fx.request() }).unwrap_err();
        assert_eq!(err.code, code::INVALID_PARAMS);
    }
    let missing = |name: &str| match name {
        "ROUNDUP_OPENCODE_BIN" => Some("/nowhere/opencode".into()),
        _ => None,
    };
    let err = launch_with(missing, &fx.request()).unwrap_err();
    assert!(err.message.contains("/nowhere/opencode"), "{}", err.message);
    assert!(!fx.data.join("agents").exists());
}

#[test]
fn oa2_discard_removes_the_config_dir_and_nothing_beside_it() {
    let fx = fixture();
    launch_with(fx.var(), &fx.request()).unwrap();
    let beside = fx.data.join("agents/70.opencode");
    std::fs::create_dir_all(&beside).unwrap();
    discard(&fx.data, "7").unwrap();
    assert!(!fx.data.join("agents/7.opencode").exists());
    assert!(beside.exists());
    discard(&fx.data, "7").unwrap();
}

#[test]
fn oa7_a_start_unpacks_moos_plugin_from_the_bundle_and_discard_removes_it() {
    let fx = fixture();
    launch_with(fx.var(), &fx.request()).unwrap();
    let moo = fx.data.join("agents/7.opencode/moo");
    for file in [
        "package.json",
        "opencode/index.ts",
        "hope/skills/intent/SKILL.md",
    ] {
        assert!(moo.join(file).is_file(), "{file}");
    }
    launch_with(fx.var(), &fx.request()).unwrap();
    discard(&fx.data, "7").unwrap();
    assert!(!moo.exists());
}

#[test]
fn oa7_user_installed_or_disabled_moo_omits_the_bundled_copy() {
    let fx = fixture();
    let dir_only = serde_json::json!([fx.data.join("agents/7.opencode").to_string_lossy()]);
    let with_moo = serde_json::json!([
        fx.data.join("agents/7.opencode").to_string_lossy(),
        fx.data.join("agents/7.opencode/moo").to_string_lossy()
    ]);
    let moo_dir = fx.data.join("agents/7.opencode/moo");
    let run = |extra: Vec<(&'static str, PathBuf)>, cwd: &Path| {
        let bin = fx.bin.clone();
        let var = move |name: &str| match name {
            "ROUNDUP_OPENCODE_BIN" => Some(bin.clone().into()),
            "PATH" => Some("/usr/bin".into()),
            _ => extra
                .iter()
                .find(|(key, _)| *key == name)
                .map(|(_, path)| path.clone().into()),
        };
        let req = Request {
            cwd,
            ..fx.request()
        };
        let (_, env) = launch_with(var, &req).unwrap();
        let config: serde_json::Value =
            serde_json::from_str(&env["OPENCODE_CONFIG_CONTENT"]).unwrap();
        config["plugin"].clone()
    };

    let unrelated_xdg = fx.data.join("xdg-unrelated");
    std::fs::create_dir_all(unrelated_xdg.join("opencode")).unwrap();
    std::fs::write(
        unrelated_xdg.join("opencode/opencode.json"),
        r#"{"plugins":["opencode-acme-plugin","github:acme/moose#main","-opencode.provider.*"]}"#,
    )
    .unwrap();
    assert_eq!(
        run(vec![("XDG_CONFIG_HOME", unrelated_xdg)], &fx.cwd),
        with_moo
    );
    assert!(moo_dir.is_dir());

    let github_xdg = fx.data.join("xdg-github");
    std::fs::create_dir_all(github_xdg.join("opencode")).unwrap();
    std::fs::write(
        github_xdg.join("opencode/opencode.json"),
        r#"{"plugins":["github:saadshahd/moo.md#main"]}"#,
    )
    .unwrap();
    assert_eq!(
        run(vec![("XDG_CONFIG_HOME", github_xdg)], &fx.cwd),
        dir_only
    );
    assert!(!moo_dir.exists());

    let jsonc_home = fx.data.join("home-jsonc");
    std::fs::create_dir_all(jsonc_home.join(".config/opencode")).unwrap();
    std::fs::write(
        jsonc_home.join(".config/opencode/opencode.jsonc"),
        "{\n  // user moo\n  \"plugins\": [\n    { \"package\": \"github:saadshahd/moo.md#main\" },\n  ],\n}\n",
    )
    .unwrap();
    assert_eq!(run(vec![("HOME", jsonc_home)], &fx.cwd), dir_only);

    let disabled_xdg = fx.data.join("xdg-disabled");
    std::fs::create_dir_all(disabled_xdg.join("opencode")).unwrap();
    std::fs::write(
        disabled_xdg.join("opencode/opencode.json"),
        r#"{"plugins":["*", "-moo"]}"#,
    )
    .unwrap();
    assert_eq!(
        run(vec![("XDG_CONFIG_HOME", disabled_xdg)], &fx.cwd),
        dir_only
    );

    let explicit_cfg = fx.data.join("explicit.json");
    std::fs::write(
        &explicit_cfg,
        r#"{"plugin":[["github:saadshahd/moo.md",{}]]}"#,
    )
    .unwrap();
    assert_eq!(
        run(vec![("OPENCODE_CONFIG", explicit_cfg)], &fx.cwd),
        dir_only
    );

    let proj = fx.data.join("proj");
    let local_moo = proj.join("local-moo");
    let local_other = proj.join("local-other");
    std::fs::create_dir_all(proj.join(".opencode")).unwrap();
    std::fs::create_dir_all(&local_moo).unwrap();
    std::fs::create_dir_all(&local_other).unwrap();
    std::fs::write(local_moo.join("package.json"), r#"{"name":"moo.md"}"#).unwrap();
    std::fs::write(local_other.join("package.json"), r#"{"name":"other"}"#).unwrap();
    std::fs::write(
        proj.join(".opencode/opencode.json"),
        r#"{"plugins":["../local-other"]}"#,
    )
    .unwrap();
    assert_eq!(run(vec![], &proj), with_moo);
    std::fs::write(
        proj.join(".opencode/opencode.json"),
        r#"{"plugins":["../local-moo"]}"#,
    )
    .unwrap();
    assert_eq!(run(vec![], &proj), dir_only);

    let discovered = fx.data.join("discovered");
    std::fs::create_dir_all(discovered.join(".opencode/plugins")).unwrap();
    std::fs::write(
        discovered.join(".opencode/plugins/custom.ts"),
        r#"export default { id: "moo", setup() {} };"#,
    )
    .unwrap();
    assert_eq!(run(vec![], &discovered), dir_only);
}

#[test]
fn oa2_the_bin_comes_from_the_roundup_override() {
    let set = |name: &str| (name == "ROUNDUP_OPENCODE_BIN").then(|| "/opt/oc".into());
    assert_eq!(launch::BIN.named(set), Path::new("/opt/oc"));
    assert_eq!(launch::BIN.named(|_| None), Path::new("opencode"));
    assert_eq!(
        launch::BIN.named(|_| Some("".into())),
        Path::new("opencode")
    );
}

#[test]
fn oa1_discovery_parsers_model_lines_and_drops_the_rest() {
    let listed = models::parse("anthropic/claude-sonnet-4\n  openai/gpt-5  \nbanner line\n\n/x\ny/\nanthropic/claude-sonnet-4\n").unwrap();
    let ids: Vec<_> = listed.iter().map(|(id, _)| id.as_str()).collect();
    assert_eq!(ids, ["anthropic/claude-sonnet-4", "openai/gpt-5"]);
}

#[test]
fn oa1_a_list_the_parser_refuses_leaves_the_builtin_list_in_force() {
    assert!(models::parse("").is_none());
    assert!(models::parse("error: not logged in\n").is_none());
    assert_eq!(models().len(), 1);
}

#[test]
fn oa4_a_prompt_the_launch_carries_is_owed_no_steer() {
    use crate::agent::Run;
    use crate::models::Adapter;
    let run = |adapter| {
        Run::starting(
            adapter,
            Arc::new(|| 0),
            contracts::agent::Ordinal::parse("1").unwrap(),
            "t".into(),
            "/".into(),
            Some("do it".into()),
            true,
            false,
        )
    };
    let carried = run(Adapter::OpenCode);
    assert!(!carried.first().pending());
    assert!(carried.first().subscribe().is_none());
    assert!(carried.input_started());
    let owed = run(Adapter::ClaudeCode);
    assert!(owed.first().pending());
    assert!(owed.input_started());
}

const CHAT_MESSAGE: &str = include_str!("recorded/chat_message.json");
const SESSION_CREATED: &str = include_str!("recorded/session_created.json");
const SESSION_UPDATED: &str = include_str!("recorded/session_updated.json");

fn recorded(json: &str) -> serde_json::Value {
    serde_json::from_str(json).unwrap()
}

#[test]
fn a9254c_only_a_user_chat_message_with_words_carries_a_prompt() {
    let chat = recorded(CHAT_MESSAGE);
    assert!(owns(&chat));
    let cut_chat = crate::hooks::cut_payload(&chat);
    assert_eq!(
        crate::hooks::see(&cut_chat).prompt,
        Some("Fix the refresh race in token.ts")
    );
    assert_eq!(crate::hooks::see(&cut_chat).name, "chat.message");

    for raw in [SESSION_CREATED, SESSION_UPDATED] {
        let payload = recorded(raw);
        assert!(owns(&payload));
        assert!(
            crate::hooks::see(&crate::hooks::cut_payload(&payload))
                .prompt
                .is_none()
        );
    }
    let mut empty = chat.clone();
    empty["output"]["parts"][0]["text"] = serde_json::json!("");
    assert!(see(&empty).unwrap().prompt.is_none());

    let mut assistant = chat.clone();
    assistant["output"]["message"]["role"] = serde_json::json!("assistant");
    assert!(see(&assistant).unwrap().prompt.is_none());

    let mut synthetic = chat.clone();
    synthetic["output"]["parts"] = serde_json::json!([
        {"type": "text", "text": "system", "synthetic": true},
        {"type": "text", "text": "real user prompt"}
    ]);
    assert_eq!(see(&synthetic).unwrap().prompt, Some("real user prompt"));

    assert!(!owns(
        &serde_json::json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"})
    ));
    assert!(!owns(
        &serde_json::json!({"hookEventName": "PreInvocation", "lastUserInput": "hi"})
    ));

    let mut huge = chat.clone();
    huge["output"]["parts"][0]["text"] = serde_json::json!("x".repeat(100_000));
    let small = cut(&huge);
    assert!(serde_json::to_vec(&small).unwrap().len() < 16 * 1024);
    assert_eq!(see(&small).unwrap().prompt.unwrap().len(), 1024);

    let (mut adapter, _) = fold();
    adapter.observe(Observation::Program {
        status: status(Kind::Idle),
        blocked: None,
    });
    assert!(adapter.observe(Observation::Signal(chat)).changed.is_none());
}

#[test]
fn a9254c_launch_installs_chat_message_plugin_calling_rup_signal() {
    let fx = fixture();
    let request = Request {
        attempt: "3",
        ..fx.request()
    };
    launch_with(fx.var(), &request).unwrap();
    let plugin = fx.data.join("agents/7.opencode/index.js");
    let source = std::fs::read_to_string(&plugin).unwrap();
    assert!(source.contains("\"chat.message\""));
    assert!(source.contains("export default"));
    assert!(source.contains("ctx.session.hook(\"prompt\""));
    assert!(source.contains(&serde_json::to_string(&fx.rup.to_string_lossy()).unwrap()));
    assert!(source.contains("[\"signal\", \"7\"]"));
    assert!(source.contains("ROUNDUP_ATTEMPT: \"3\""));

    let elsewhere = fx.data.join("elsewhere");
    std::fs::create_dir_all(&elsewhere).unwrap();
    std::fs::remove_dir_all(fx.data.join("agents/7.opencode")).unwrap();
    std::os::unix::fs::symlink(&elsewhere, fx.data.join("agents/7.opencode")).unwrap();
    let err = launch_with(fx.var(), &request).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(std::fs::read_dir(&elsewhere).unwrap().next().is_none());
}

#[test]
fn oa2_the_inline_config_names_the_brief_file_beside_the_users_instructions() {
    let fx = fixture();
    for (role, mcp) in [(Role::Agent, false), (Role::Door, true)] {
        let request = Request {
            role,
            mcp,
            reports: true,
            ..fx.request()
        };
        let file = fx.data.join("agents/7.opencode/brief.md");
        assert_eq!(
            fx.config(&request)["instructions"],
            serde_json::json!([file.to_string_lossy()])
        );
        assert_eq!(
            std::fs::read_to_string(file).unwrap(),
            brief::text(role, mcp, true),
            "{role:?}"
        );
    }
}

#[test]
fn scw1_the_tool_hooks_name_the_files_a_call_wrote_and_the_ends_of_a_shell_call() {
    use crate::hooks::{Shell, Writes, cut_payload, writes};
    let recorded: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("recorded/tool_hooks.json")).unwrap();
    let read: Vec<Writes> = recorded
        .iter()
        .map(|payload| writes(&cut_payload(payload)))
        .collect();
    let wrote = |path: &str| Writes {
        paths: vec![format!("/private/tmp/project/{path}")],
        shell: None,
        ..Writes::default()
    };
    let shell = |end| Writes {
        shell: Some(end),
        ..Writes::default()
    };
    assert_eq!(
        read,
        [
            wrote("docs/w.md"),
            wrote("a.txt"),
            shell(Shell::Started),
            shell(Shell::Ended)
        ]
    );
    let mut failed = recorded[1].clone();
    failed["status"] = serde_json::json!("error");
    assert_eq!(writes(&failed), Writes::default());
}

#[test]
fn oa10_hook_reads_and_cuts_valid_session_ids_and_rejects_malformed_ones() {
    let chat = recorded(CHAT_MESSAGE);
    let cut_chat = crate::hooks::cut_payload(&chat);
    assert_eq!(
        crate::hooks::see(&cut_chat).conversation,
        Some("ses_00000000000000000000000001")
    );
    let created = recorded(SESSION_CREATED);
    let cut_created = crate::hooks::cut_payload(&created);
    assert_eq!(
        crate::hooks::see(&cut_created).conversation,
        Some("ses_00000000000000000000000001")
    );
    let ack = launch_ack("ses_abc123XYZ");
    let seen = crate::hooks::see(&ack);
    assert_eq!(seen.conversation, Some("ses_abc123XYZ"));
    assert!(seen.session_start);
    assert!(matches!(seen.source, Some(crate::Source::Resume)));
    assert!(crate::registration::is_resume_ack(
        &ack,
        "ses_abc123XYZ",
        false
    ));
    assert!(!crate::registration::is_resume_ack(
        &ack,
        "ses_other",
        false
    ));

    for bad in [
        "",
        "ses_",
        "not_a_session",
        "--flag",
        "ses_bad space",
        "ses_bad/slash",
        &format!("ses_{}", "a".repeat(61)),
    ] {
        let mut payload = chat.clone();
        payload["input"]["sessionID"] = serde_json::json!(bad);
        payload["output"]["message"]["sessionID"] = serde_json::json!(bad);
        assert_eq!(see(&payload).unwrap().conversation, None, "{bad:?}");
    }
}

#[test]
fn ww7_an_opencode_permission_prompt_records_a_quick_ask_with_y_and_n() {
    let (mut adapter, _) = fold();
    let mut blocked = status(Kind::NeedsYou);
    blocked.label = "Allow bash: git push\nmore".into();
    let folded = adapter.observe(Observation::Program {
        status: blocked,
        blocked: Some(terminal::BlockedKind::Permission),
    });
    let record = folded.changed.unwrap().waiting.unwrap();
    assert_eq!(record.weight, contracts::Weight::Quick);
    assert_eq!(record.ask.as_deref(), Some("Allow bash: git push"));
    assert_eq!(record.keys, Some(vec!["y".to_owned(), "n".to_owned()]));
}

#[test]
fn oa2_the_model_is_pinned_through_model_resolve_hook() {
    let fx = fixture();
    let hook = "ctx.session.hook(\"experimental.model.resolve\"";
    let script = |request: &Request| {
        launch_with(fx.var(), request).unwrap();
        std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap()
    };
    let flash = script(&Request {
        model: Some("opencode-go/glm-5.3-flash"),
        ..fx.request()
    });
    assert!(flash.contains(hook));
    assert!(flash.contains("const pin = { providerID: \"opencode-go\", id: \"glm-5.3-flash\" };"));
    assert!(flash.contains("event.model = pin;"));
    let nested = script(&Request {
        model: Some("openrouter/z-ai/glm-5.3-flash"),
        ..fx.request()
    });
    assert!(
        nested.contains("const pin = { providerID: \"openrouter\", id: \"z-ai/glm-5.3-flash\" };")
    );
    let none = script(&Request {
        model: None,
        ..fx.request()
    });
    assert!(!none.contains(hook));
    let resumed = script(&Request {
        model: Some("opencode-go/glm-5.3-flash"),
        resume: Some("ses_abc123"),
        ..fx.request()
    });
    assert!(!resumed.contains(hook));
}

#[test]
fn oa2_the_model_is_pinned_at_each_prompt_admission() {
    let fx = fixture();
    let flash = Request {
        model: Some("opencode-go/glm-5.3-flash"),
        ..fx.request()
    };
    launch_with(fx.var(), &flash).unwrap();
    let source = std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap();
    assert!(source.contains("ctx.session.switchModel"));
    assert!(source.contains("const pin = { providerID: \"opencode-go\", id: \"glm-5.3-flash\" };"));

    let nested = Request {
        model: Some("openrouter/z-ai/glm-5.3-flash"),
        ..fx.request()
    };
    launch_with(fx.var(), &nested).unwrap();
    let source = std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap();
    assert!(
        source.contains("const pin = { providerID: \"openrouter\", id: \"z-ai/glm-5.3-flash\" };")
    );

    let none = Request {
        model: None,
        ..fx.request()
    };
    launch_with(fx.var(), &none).unwrap();
    let source = std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap();
    assert!(source.contains("const pin = null;"));

    let resumed = Request {
        model: Some("opencode-go/glm-5.3-flash"),
        resume: Some("ses_abc123"),
        ..fx.request()
    };
    launch_with(fx.var(), &resumed).unwrap();
    let source = std::fs::read_to_string(fx.data.join("agents/7.opencode/index.js")).unwrap();
    assert!(source.contains("const pin = null;"));
}

#[path = "inbox_tests.rs"]
mod inbox_tests;

#[path = "turn_tests.rs"]
mod turn_tests;

#[test]
fn qc1_opencode_marks_a_stop_apart_from_a_permission() {
    let (mut adapter, _) = fold();
    let mut blocked = status(Kind::NeedsYou);
    blocked.label = "Allow bash: git push".into();
    let permission = adapter.observe(Observation::Program {
        status: blocked,
        blocked: Some(terminal::BlockedKind::Permission),
    });
    assert!(!permission.changed.unwrap().waiting.unwrap().stop);
    let (mut other, _) = fold();
    let mut asked = status(Kind::NeedsYou);
    asked.label = "Which branch?".into();
    let stop = other.observe(Observation::Program {
        status: asked,
        blocked: None,
    });
    assert!(stop.changed.unwrap().waiting.unwrap().stop);
}

#[test]
fn whc1c_the_opencode_plugin_sends_the_before_event_for_its_file_tools() {
    let id = crate::AgentId::parse("7").unwrap();
    let script = super::launch::plugin_script("rup", id, "1", None, None, false).unwrap();
    assert!(script.contains("const WRITERS = [\"write\", \"edit\", \"patch\"];"));
    assert!(script.contains("!WRITERS.includes(event?.tool)"));
    assert!(script.contains("ctx.tool?.hook(\"execute.before\""));
}
