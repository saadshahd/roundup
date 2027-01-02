use super::*;
use crate::codex::launch::{Request, hook_hash, launch_with, skill_list};
use crate::{AgentAdapter, Folded, Observation, Role, brief};
use contracts::{Kind, Status};
use rpc::code;
use std::collections::BTreeMap;
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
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
fn ca3_the_program_status_gives_the_kind() {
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
fn ca3_a_blocked_report_without_words_is_readable() {
    let (mut adapter, _) = fold();
    let folded = adapter.observe(Observation::Program {
        status: Status {
            label: String::new(),
            ..status(Kind::NeedsYou)
        },
        blocked: Some(terminal::BlockedKind::Permission),
    });
    assert_eq!(kind(&folded), Some(Kind::NeedsYou));
    assert_eq!(
        folded.changed.map(|s| s.label),
        Some("needs permission".into())
    );
}

#[test]
fn ca3_exit_and_stop_fold_as_every_engine_does() {
    let (mut failed, _) = fold();
    let folded = failed.observe(Observation::Exit { code: Some(3) });
    assert_eq!(folded.changed.map(|s| s.label), Some("exited 3".into()));
    let (mut stopped, _) = fold();
    assert_eq!(
        kind(&stopped.observe(Observation::Stopped)),
        Some(Kind::Idle)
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
fn ca8_a_stop_without_a_done_report_is_idle_stopped() {
    let (mut adapter, _) = fold();
    adapter.observe(Observation::Program {
        status: status(Kind::Working),
        blocked: None,
    });
    let folded = adapter.observe(Observation::Stopped);
    assert_eq!(kind(&folded), Some(Kind::Idle));
    assert_eq!(folded.changed.map(|s| s.label), Some("stopped".into()));
}

#[test]
fn ca8_a_stop_keeps_a_done_or_needs_you_status() {
    for report in [Kind::Done, Kind::NeedsYou] {
        let (mut adapter, _) = fold();
        adapter.observe(Observation::Program {
            status: status(report),
            blocked: None,
        });
        assert!(adapter.observe(Observation::Stopped).changed.is_none());
        let (stopped, _) = (adapter.observe(Observation::Tick).view, ());
        assert_eq!(stopped.status.map(|s| s.kind), Some(report));
    }
}

#[test]
fn ca8_a_clean_exit_without_a_done_report_is_idle_stopped() {
    let (mut adapter, _) = fold();
    let folded = adapter.observe(Observation::Exit { code: Some(0) });
    assert_eq!(kind(&folded), Some(Kind::Idle));
    assert_eq!(folded.changed.map(|s| s.label), Some("stopped".into()));
}

#[test]
fn ca3_a_delivery_starts_a_turn_only_from_idle() {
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
fn ca3_signals_titles_ticks_and_snapshots_fold_nothing() {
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
fn ca3_a_reopen_restores_the_saved_status_and_keeps_the_finish_count() {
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
fn ca3_the_finish_count_survives_and_a_working_turn_counts_once() {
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

struct Fixture {
    _tmp: tempfile::TempDir,
    cwd: PathBuf,
    rup: PathBuf,
    bin: PathBuf,
    data: PathBuf,
    home: PathBuf,
}

fn fixture() -> Fixture {
    let tmp = tempfile::tempdir().unwrap();
    let root = tmp.path().canonicalize().unwrap();
    let cwd = root.join("work");
    std::fs::create_dir_all(&cwd).unwrap();
    let (rup, bin) = (root.join("rup"), root.join("codex"));
    for file in [&rup, &bin] {
        std::fs::write(file, "#!/bin/sh\n").unwrap();
        std::fs::set_permissions(file, std::fs::Permissions::from_mode(0o755)).unwrap();
    }
    let home = root.join("codex-home");
    for (name, _) in crate::plugins::PLUGINS {
        std::fs::create_dir_all(home.join("plugins/cache/moo-md").join(name).join("1.0.0"))
            .unwrap();
    }
    Fixture {
        _tmp: tmp,
        cwd,
        rup,
        bin,
        data: root.join("data"),
        home,
    }
}

impl Fixture {
    fn request(&self) -> Request<'_> {
        Request {
            data: &self.data,
            id: "7",
            attempt: "3",
            cwd: &self.cwd,
            prompt: None,
            model: None,
            effort: None,
            mcp: false,
            reports: true,
            role: Role::Agent,
            rup: &self.rup,
            resume: None,
            machine: None,
        }
    }

    fn var(&self) -> impl Fn(&str) -> Option<OsString> + use<> {
        let (bin, home) = (self.bin.clone(), self.home.clone());
        move |name| match name {
            "ROUNDUP_CODEX_BIN" => Some(bin.clone().into()),
            "PATH" => Some("/usr/bin".into()),
            "CODEX_HOME" => Some(home.clone().into()),
            _ => None,
        }
    }
}

#[test]
fn ca2_a_start_carries_its_cwd_agent_id_and_path() {
    let fx = fixture();
    let (argv, env) = launch_with(fx.var(), &fx.request()).unwrap();
    assert_eq!(
        argv[..3],
        [
            fx.bin.to_string_lossy(),
            "--cd".into(),
            fx.cwd.to_string_lossy()
        ]
    );
    assert_eq!(env["ROUNDUP_AGENT_ID"], "7");
    assert_eq!(env["ROUNDUP_ATTEMPT"], "3");
    assert_eq!(
        env["PATH"],
        format!("{}:/usr/bin", fx.rup.parent().unwrap().display())
    );
}

#[test]
fn amg7_a_codex_launch_marks_the_agent_with_the_daemons_socket() {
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
fn ca2_the_launch_adds_no_flag_but_cd_and_overrides() {
    let fx = fixture();
    let request = Request {
        prompt: Some("fix it"),
        model: Some("gpt-5"),
        effort: Some("high"),
        mcp: true,
        reports: true,
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &request).unwrap();
    assert_eq!(
        argv[1..3],
        ["--cd".to_owned(), fx.cwd.to_string_lossy().into_owned()]
    );
    let (overrides, prompt) = argv[3..].split_at(argv.len() - 5);
    assert_eq!(prompt, ["--", "fix it"]);
    for pair in overrides.chunks(2) {
        assert_eq!(pair[0], "-c", "{pair:?}");
        assert!(!pair[1].starts_with('-'), "{pair:?}");
    }
}

#[test]
fn ca2_the_model_and_effort_ride_the_argv() {
    let fx = fixture();
    let request = Request {
        model: Some("gpt-5"),
        effort: Some("high"),
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &request).unwrap();
    assert_eq!(
        argv[3..7],
        ["-c", "model=gpt-5", "-c", "model_reasoning_effort=high"]
    );
    let (bare, _) = launch_with(fx.var(), &fx.request()).unwrap();
    assert!(
        !bare
            .iter()
            .any(|arg| arg.starts_with("model=") || arg.starts_with("model_reasoning_effort="))
    );
}

#[test]
fn ca2_the_opening_prompt_is_the_final_positional() {
    let fx = fixture();
    let request = Request {
        prompt: Some("-fix the bug"),
        model: Some("gpt-5"),
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &request).unwrap();
    assert_eq!(argv[argv.len() - 2..], ["--", "-fix the bug"]);
}

#[test]
fn ca2_mcp_on_adds_the_roundup_overrides_and_off_adds_none() {
    let fx = fixture();
    let on = Request {
        mcp: true,
        reports: true,
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &on).unwrap();
    assert_eq!(
        argv[3..9],
        [
            "-c".to_owned(),
            format!("mcp_servers.roundup.command={:?}", fx.rup.to_string_lossy()),
            "-c".to_owned(),
            "mcp_servers.roundup.args=[\"mcp\", \"7\"]".to_owned(),
            "-c".to_owned(),
            format!(
                "mcp_servers.roundup.env={{RUPD_SOCKET={:?}}}",
                rpc::socket_path().unwrap().to_string_lossy()
            ),
        ]
    );
    let (off, _) = launch_with(fx.var(), &fx.request()).unwrap();
    assert!(!off.iter().any(|arg| arg.contains("mcp_servers")));
}

#[test]
fn ca2_codex_home_is_never_set() {
    let fx = fixture();
    let (_, env) = launch_with(fx.var(), &fx.request()).unwrap();
    assert!(!env.contains_key("CODEX_HOME"));
}

#[test]
fn ca2_a_machine_launch_is_refused_loudly() {
    let fx = fixture();
    let request = Request {
        machine: Some("box"),
        ..fx.request()
    };
    let err = launch_with(fx.var(), &request).unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    assert!(err.message.contains("box"), "{}", err.message);
}

const SESSION: &str = "01960000-0000-7000-8000-000000000001";

#[test]
fn rd10550c_a_done_codex_agent_saves_its_session_id() {
    let payload = crate::codex::cut(&recorded("UserPromptSubmit"));
    assert_eq!(crate::hooks::see(&payload).conversation, Some(SESSION));
}

#[test]
fn rd10550c_a_codex_resume_names_the_saved_session() {
    let fx = fixture();
    let request = Request {
        resume: Some(SESSION),
        prompt: Some("go on"),
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &request).unwrap();
    assert_eq!(argv[1..3], ["resume", SESSION]);
    assert!(
        argv.contains(&"--cd".to_owned())
            && argv
                .iter()
                .any(|a| a.starts_with("model_instructions")
                    || a.starts_with("developer_instructions"))
    );
    assert_eq!(argv.iter().filter(|a| *a == "go on").count(), 1);
    let ack = crate::codex::launch_ack(SESSION);
    assert!(crate::registration::is_resume_ack(&ack, SESSION, false));
}

#[test]
fn rd10550c_a_codex_agent_without_a_session_id_still_refuses_resume() {
    let mut payload = recorded("UserPromptSubmit");
    payload.as_object_mut().unwrap().remove("session_id");
    assert_eq!(
        crate::hooks::see(&crate::codex::cut(&payload)).conversation,
        None
    );
}

#[test]
fn ca2_the_bin_comes_from_the_roundup_override() {
    let fx = fixture();
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    assert_eq!(argv[0], fx.bin.to_string_lossy());
    assert_eq!(super::launch::BIN.named(|_| None), "codex");
    assert_eq!(super::launch::BIN.named(|_| Some(OsString::new())), "codex");
}

#[test]
fn ca2_a_missing_binary_is_refused_before_a_terminal_starts() {
    let fx = fixture();
    let missing = |name: &str| match name {
        "ROUNDUP_CODEX_BIN" => Some("/nowhere/codex".into()),
        _ => None,
    };
    let err = launch_with(missing, &fx.request()).unwrap_err();
    assert!(err.message.contains("/nowhere/codex"), "{}", err.message);
    let on_path = |name: &str| (name == "PATH").then(|| "/nowhere".into());
    let err = launch_with(on_path, &fx.request()).unwrap_err();
    assert!(err.message.contains("ROUNDUP_CODEX_BIN"), "{}", err.message);
}

#[test]
fn ca4_a_prompt_the_launch_carries_is_owed_no_steer() {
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
    let carried = run(Adapter::Codex);
    assert!(!carried.first().pending());
    assert!(carried.first().subscribe().is_none());
    assert!(carried.input_started());
}

fn recorded(event: &str) -> serde_json::Value {
    let text = match event {
        "UserPromptSubmit" => include_str!("recorded/user_prompt_submit.json"),
        "SessionStart" => include_str!("recorded/session_start.json"),
        other => panic!("no recording of {other}"),
    };
    serde_json::from_str(text).unwrap()
}

#[test]
fn a9254b_launch_wires_user_prompt_submit_hook_and_attempt() {
    let fx = fixture();
    let spaced = fx
        ._tmp
        .path()
        .canonicalize()
        .unwrap()
        .join("with space/rup");
    std::fs::create_dir_all(spaced.parent().unwrap()).unwrap();
    std::fs::write(&spaced, "#!/bin/sh\n").unwrap();
    std::fs::set_permissions(&spaced, std::fs::Permissions::from_mode(0o755)).unwrap();
    let request = Request {
        rup: &spaced,
        attempt: "9",
        ..fx.request()
    };
    let (argv, env) = launch_with(fx.var(), &request).unwrap();
    let hook = argv
        .iter()
        .find(|arg| arg.starts_with("hooks.UserPromptSubmit="))
        .expect("UserPromptSubmit hook override");
    let expected_command = format!(
        "'{}' signal \"$ROUNDUP_AGENT_ID\"; echo '{{}}'",
        spaced.display()
    );
    let expected_value = serde_json::to_string(&expected_command).unwrap();
    assert_eq!(
        hook,
        &format!(
            "hooks.UserPromptSubmit=[{{hooks=[{{type=\"command\",command={expected_value},timeout=5}}]}}]"
        )
    );
    assert_eq!(env["ROUNDUP_ATTEMPT"], "9");
    assert!(!env.contains_key("CODEX_HOME"));

    let trust = argv
        .iter()
        .find(|arg| arg.starts_with("hooks.state="))
        .expect("hook trust override");
    assert!(trust.contains(&format!(
        "\"/<session-flags>/config.toml:user_prompt_submit:0:0\"={{trusted_hash=\"{}\"}}",
        hook_hash("user_prompt_submit", &expected_value, 5)
    )));
}

#[test]
fn a9254b_the_trusted_hash_is_the_one_codex_computes() {
    let command =
        serde_json::to_string("/opt/roundup/rup signal \"$ROUNDUP_AGENT_ID\"; echo '{}'").unwrap();
    assert_eq!(
        hook_hash("user_prompt_submit", &command, 5),
        "sha256:c6f0ef996428489ee31065828e259adafe57dfea1c1d5b86b9753cf7cde2b8f6"
    );
}

#[test]
fn a9254b_codex_hook_reads_only_user_prompt_submit_and_cuts_extra_fields() {
    let payload = recorded("UserPromptSubmit");
    assert!(owns(&payload));
    let cut = crate::hooks::cut_payload(&payload);
    assert!(owns(&cut));
    let keys: Vec<_> = cut
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert_eq!(keys, ["hook_event_name", "turn_id", "session_id", "prompt"]);
    let seen = crate::hooks::see(&cut);
    assert_eq!(seen.name, "UserPromptSubmit");
    assert_eq!(seen.prompt, Some("Fix the refresh race in token.ts"));
    assert!(seen.turn_start);
    assert!(!seen.session_start);
    assert!(seen.conversation.is_some() && seen.transcript.is_none());

    let mut empty = payload.clone();
    empty["prompt"] = serde_json::json!("");
    assert!(crate::hooks::see(&empty).prompt.is_none());

    let mut pre_tool = payload.clone();
    pre_tool["hook_event_name"] = serde_json::json!("PreToolUse");
    assert!(owns(&pre_tool));
    assert!(crate::hooks::see(&pre_tool).prompt.is_none());

    assert!(
        crate::hooks::see(&recorded("SessionStart"))
            .prompt
            .is_none()
    );

    let (mut adapter, _) = fold();
    adapter.observe(Observation::Program {
        status: status(Kind::Idle),
        blocked: None,
    });
    assert!(
        adapter
            .observe(Observation::Signal(payload))
            .changed
            .is_none()
    );
}

fn root_text(fx: &Fixture) -> String {
    fx.data
        .join("agents/7.codex/moo")
        .to_string_lossy()
        .into_owned()
}

fn hook_settings(argv: &[String]) -> BTreeMap<&str, &str> {
    argv.iter()
        .filter_map(|arg| arg.strip_prefix("hooks.")?.split_once('='))
        .filter(|(event, _)| *event != "state")
        .collect()
}

#[test]
fn ca2_a_start_without_moo_installed_carries_moos_hooks_once_and_discard_removes_them() {
    let fx = fixture();
    let empty = fx.data.join("no-codex-home");
    let var = |name: &str| {
        (name == "CODEX_HOME")
            .then(|| empty.clone().into())
            .or_else(|| fx.var()(name))
    };
    let (argv, env) = launch_with(var, &fx.request()).unwrap();
    assert_eq!(env["ROUNDUP_MOO_ROOT"], root_text(&fx));
    let hooks = hook_settings(&argv);
    assert_eq!(
        hooks.keys().copied().collect::<Vec<_>>(),
        [
            "PostToolUse",
            "PreToolUse",
            "SessionStart",
            "Stop",
            "SubagentStart",
            "SubagentStop",
            "UserPromptSubmit"
        ]
    );
    let prompt = hooks["UserPromptSubmit"];
    assert!(prompt.find(" signal ").unwrap() < prompt.find("hooks/codex/run.sh").unwrap());
    let root = fx.data.join("agents/7.codex/moo");
    assert!(
        !prompt.contains(&fx.data.display().to_string()),
        "hook text names no Agent path"
    );
    for name in ["hope", "hunch", "hold"] {
        assert!(root.join(name).join("hooks/codex.json").is_file());
        let export = format!("export PLUGIN_ROOT=\\\"$ROUNDUP_MOO_ROOT/{name}\\\"");
        assert!(hooks["SessionStart"].contains(&export), "{name}");
    }
    assert!(hooks["SessionStart"].contains("hooks/codex/plain.sh"));
    assert!(fx.data.join("agents/7.codex/data/hope").is_dir());
    discard(&fx.data, "7").unwrap();
    assert!(!fx.data.join("agents/7.codex").exists());
}

#[test]
fn ca2_a_moo_plugin_installed_in_codex_gets_no_hook_from_roundup() {
    let fx = fixture();
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    assert_eq!(
        hook_settings(&argv).keys().copied().collect::<Vec<_>>(),
        [
            "PostToolUse",
            "PreToolUse",
            "Stop",
            "SubagentStart",
            "SubagentStop",
            "UserPromptSubmit"
        ]
    );
    assert!(!fx.data.join("agents/7.codex").exists());
    std::fs::remove_dir_all(fx.home.join("plugins/cache/moo-md/hold")).unwrap();
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    let hooks = hook_settings(&argv);
    assert!(hooks["SessionStart"].contains("hooks/codex/plain.sh"));
    assert!(!hooks["UserPromptSubmit"].contains("hope"));
}

fn instructions(argv: &[String]) -> String {
    let value = argv
        .iter()
        .find_map(|arg| arg.strip_prefix("developer_instructions="))
        .expect("developer_instructions override");
    serde_json::from_str(value).unwrap()
}

#[test]
fn ca9_a_launch_lists_every_bundled_skill_after_the_brief() {
    let fx = fixture();
    std::fs::remove_dir_all(&fx.home).unwrap();
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    let text = instructions(&argv);
    let list = text
        .strip_prefix(&brief::text(Role::Agent, false, true))
        .expect("the Brief comes first");
    assert!(list.contains("\n- hope:intent: "), "{list}");
    assert!(list.contains("\n- structure:sketch: "), "{list}");
    let root = fx.data.join("agents/7.codex/moo");
    assert!(list.contains(&format!(
        "`{}/<plugin>/skills/<skill>/SKILL.md`",
        root.display()
    )));
    let names: Vec<(&str, &str)> = list
        .lines()
        .filter_map(|line| line.strip_prefix("- ")?.split_once(": ")?.0.split_once(':'))
        .collect();
    for (plugin, _) in crate::plugins::PLUGINS {
        assert!(names.iter().any(|(p, _)| *p == plugin), "{plugin}");
    }
    for (plugin, skill) in names {
        let file = root
            .join(plugin)
            .join("skills")
            .join(skill)
            .join("SKILL.md");
        assert!(file.is_file(), "{plugin}:{skill}");
    }
}

#[test]
fn ca9_a_resumed_launch_carries_the_same_list() {
    let fx = fixture();
    std::fs::remove_dir_all(&fx.home).unwrap();
    let (first, _) = launch_with(fx.var(), &fx.request()).unwrap();
    let resume = Request {
        resume: Some("01890a5d-ac96-774b-bcce-b302099a8057"),
        ..fx.request()
    };
    let (argv, _) = launch_with(fx.var(), &resume).unwrap();
    assert_eq!(instructions(&argv), instructions(&first));
}

#[test]
fn ca9_a_user_only_skill_is_not_listed() {
    let tmp = tempfile::tempdir().unwrap();
    for (name, flag) in [
        ("shown", ""),
        ("hidden", "disable-model-invocation: true\n"),
    ] {
        let folder = tmp.path().join("p/skills").join(name);
        std::fs::create_dir_all(&folder).unwrap();
        let text = format!("---\nname: {name}\ndescription: Does {name}.\n{flag}---\nbody\n");
        std::fs::write(folder.join("SKILL.md"), text).unwrap();
    }
    let list = skill_list(tmp.path(), &["p"]).unwrap();
    assert!(list.contains("\n- p:shown: Does shown."), "{list}");
    assert!(!list.contains("p:hidden"), "{list}");
}

#[test]
fn ca9_a_plugin_installed_since_the_last_launch_is_not_listed_again() {
    let fx = fixture();
    let cache = fx.home.join("plugins/cache/moo-md");
    std::fs::remove_dir_all(&cache).unwrap();
    launch_with(fx.var(), &fx.request()).unwrap();
    std::fs::create_dir_all(cache.join("hope/1.0.0")).unwrap();
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    let text = instructions(&argv);
    assert!(!text.contains("\n- hope:"));
    assert!(text.contains("\n- structure:sketch: "));
    assert!(!fx.data.join("agents/7.codex/moo/hope").exists());
}

#[test]
fn ca2_the_launch_adds_the_brief_to_codexs_own_instructions() {
    let fx = fixture();
    for (role, mcp) in [(Role::Agent, false), (Role::Door, true)] {
        let request = Request {
            role,
            mcp,
            reports: true,
            ..fx.request()
        };
        let (argv, _) = launch_with(fx.var(), &request).unwrap();
        let set = argv.windows(2).find_map(|pair| {
            (pair[0] == "-c")
                .then(|| pair[1].strip_prefix("developer_instructions="))
                .flatten()
        });
        assert_eq!(
            set.map(|text| serde_json::from_str::<String>(text).unwrap()),
            Some(brief::text(role, mcp, true)),
            "{role:?}"
        );
    }
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    assert!(
        !argv
            .iter()
            .any(|arg| arg.contains("model_instructions_file"))
    );
}

#[test]
fn scw3_the_launch_hooks_pre_and_post_tool_use_and_trusts_them() {
    let fx = fixture();
    let (argv, _) = launch_with(fx.var(), &fx.request()).unwrap();
    let trust = argv
        .iter()
        .find(|arg| arg.starts_with("hooks.state="))
        .expect("hook trust override");
    let user_prompt = argv
        .iter()
        .find(|arg| arg.starts_with("hooks.UserPromptSubmit="))
        .unwrap();
    let command = user_prompt
        .split("command=")
        .nth(1)
        .and_then(|rest| rest.split(",timeout").next())
        .unwrap();
    for (event, name) in [
        ("PreToolUse", "pre_tool_use"),
        ("PostToolUse", "post_tool_use"),
    ] {
        let hook = argv
            .iter()
            .find(|arg| arg.starts_with(&format!("hooks.{event}=")))
            .unwrap_or_else(|| panic!("{event} hook override"));
        assert!(hook.contains(&format!("command={command}")));
        assert!(trust.contains(&format!(
            "\"/<session-flags>/config.toml:{name}:0:0\"={{trusted_hash=\"{}\"}}",
            hook_hash(name, command, 5)
        )));
    }
}

#[test]
fn scw3_the_codex_tool_hooks_name_the_files_a_call_wrote_and_the_ends_of_a_shell_call() {
    use crate::hooks::{Shell, writes};
    let recorded: Vec<serde_json::Value> =
        serde_json::from_str(include_str!("recorded/tool_hooks.json")).unwrap();
    let cut: Vec<_> = recorded.iter().map(crate::codex::cut).collect();
    let [patch, start, end] = &cut[..] else {
        panic!("three recordings")
    };
    let read = writes(patch);
    assert_eq!(
        read.paths,
        [
            "/private/tmp/roundup-codex/repo/a.txt",
            "/private/tmp/roundup-codex/repo/gone.txt",
            "/private/tmp/roundup-codex/repo/moved.txt",
            "/private/tmp/roundup-codex/repo/moved/here.txt",
            "/private/tmp/roundup-codex/repo/notes/new.md",
        ]
    );
    assert_eq!(read.shell, None);
    assert_eq!(writes(start).shell, Some(Shell::Started));
    assert_eq!(writes(end).shell, Some(Shell::Ended));
    assert!(writes(end).paths.is_empty());
    let mut before = recorded[0].clone();
    before["hook_event_name"] = "PreToolUse".into();
    assert!(writes(&before).paths.is_empty());
    assert_eq!(writes(&before).before, read.paths);
}

fn offered(config: Option<&str>) -> Vec<(String, String)> {
    let home = tempfile::tempdir().unwrap();
    if let Some(text) = config {
        std::fs::write(home.path().join("config.toml"), text).unwrap();
    }
    let dir = home.path().to_owned();
    super::models::models_with(move |name| (name == "CODEX_HOME").then(|| dir.clone().into()))
}

fn ids(models: &[(String, String)]) -> Vec<&str> {
    models.iter().map(|(id, _)| id.as_str()).collect()
}

#[test]
fn ca7_the_configured_model_is_offered_first() {
    let models = offered(Some(
        "model = \"gpt-6-astra\"\n[profiles.x]\nmodel = \"other\"\n",
    ));
    assert_eq!(ids(&models), ["gpt-6-astra", "gpt-5-codex", "gpt-5"]);
    assert_eq!(models[0].1, "gpt-6-astra");
}

#[test]
fn ca7_a_missing_or_malformed_config_leaves_the_builtin_list() {
    for config in [
        None,
        Some("model = "),
        Some("model = 5\n"),
        Some("approval_policy = \"never\"\n"),
    ] {
        assert_eq!(
            ids(&offered(config)),
            ["gpt-5-codex", "gpt-5"],
            "{config:?}"
        );
    }
}

#[test]
fn ca7_a_configured_builtin_id_is_listed_once() {
    assert_eq!(
        ids(&offered(Some("model = \"gpt-5\"\n"))),
        ["gpt-5", "gpt-5-codex"]
    );
}

#[test]
fn ww7_a_codex_permission_prompt_records_a_quick_ask_with_y_and_n() {
    let (mut adapter, _) = fold();
    let mut blocked = status(Kind::NeedsYou);
    blocked.label = "Allow bash: git push".into();
    let folded = adapter.observe(Observation::Program {
        status: blocked,
        blocked: Some(terminal::BlockedKind::Permission),
    });
    let record = folded.changed.unwrap().waiting.unwrap();
    assert_eq!(record.weight, contracts::Weight::Quick);
    assert_eq!(record.ask.as_deref(), Some("Allow bash: git push"));
    assert_eq!(record.keys, Some(vec!["y".to_owned(), "n".to_owned()]));
    let (mut other, _) = fold();
    let folded = other.observe(Observation::Program {
        status: status(Kind::NeedsYou),
        blocked: Some(terminal::BlockedKind::Question),
    });
    assert!(folded.changed.unwrap().waiting.is_none());
}

#[tokio::test(start_paused = true)]
async fn cw3_a_child_wake_resumes_an_idle_codex_parent_with_no_channel() {
    use crate::agent::Runs;
    use contracts::Actor;
    use contracts::agent::Channel;

    let watched = crate::tests::Watched::named();
    let shared = &watched.shared;
    rusqlite::Connection::open(watched._dir.path().join("agents.db"))
        .unwrap()
        .execute("UPDATE nodes SET engine = 'codex' WHERE id = 7013", [])
        .unwrap();
    let channel = |shared: &crate::Shared| crate::events::channel_in(shared.runs().agent("7013"));
    shared.set_channel(Actor::daemon(), "7013", "1", Channel::Missing);
    assert_eq!(channel(shared), Some(Channel::Missing));

    shared
        .observe(
            Actor::daemon(),
            "7013",
            "1",
            Observation::Signal(recorded("SessionStart")),
        )
        .unwrap();

    assert_eq!(channel(shared), Some(Channel::Up));
}

#[test]
fn qc1_codex_marks_a_stop_apart_from_a_permission() {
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
fn ca8_a_stop_before_the_first_turn_shows_stopped_not_working() {
    let mut run = crate::agent::Run::starting(
        crate::models::Adapter::Codex,
        std::sync::Arc::new(|| 0),
        contracts::agent::Ordinal::parse("1").unwrap(),
        "1".into(),
        "/".into(),
        Some("Repair the form.".into()),
        true,
        true,
    );
    let (status, _) = run.observe(crate::Observation::Stopped);
    let shown = run.until_first_turn(status.unwrap());
    assert_eq!(
        (shown.kind, shown.label.as_str()),
        (contracts::Kind::Idle, contracts::agent::STOPPED_LABEL)
    );
}
