use super::*;
use crate::Role;
use crate::agy::launch::{Request, launch_with};
use crate::claude_code::Permission;
use crate::{AgentAdapter, Folded, Observation};
use contracts::{Kind, Status};
use rpc::code;
use serde_json::{Value, json};
use std::ffi::OsString;
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

const CONVERSATION: &str = "ec0c9c1a-5b7e-4d3a-9f2e-1d6a7b8c9d01";

pub(super) fn recorded(event: &str) -> Value {
    let text = match event {
        "SessionStart" => include_str!("recorded/session_start.json"),
        "PreInvocation" => include_str!("recorded/pre_invocation.json"),
        "PostInvocation" => include_str!("recorded/post_invocation.json"),
        "Stop" => include_str!("recorded/stop.json"),
        other => panic!("no recording of {other}"),
    };
    serde_json::from_str(text).unwrap()
}

pub(super) fn kind(folded: &Folded) -> Option<Kind> {
    folded.changed.as_ref().map(|status| status.kind)
}

pub(super) fn fold() -> Box<dyn AgentAdapter + Send> {
    let now = Arc::new(AtomicI64::new(1));
    starting(move || now.load(Ordering::SeqCst)).0
}

pub(super) fn signal(adapter: &mut Box<dyn AgentAdapter + Send>, payload: Value) -> Folded {
    adapter.observe(Observation::Signal(payload))
}

#[test]
fn ay3_a_turn_is_working_from_its_first_model_call_to_its_stop() {
    let mut adapter = fold();
    let first = adapter.observe(Observation::Finished(0));
    assert_eq!(first.view.status.as_ref().map(|s| s.kind), Some(Kind::Idle));
    assert!(first.view.status_source.is_hooked());
    assert!(
        signal(&mut adapter, recorded("SessionStart"))
            .changed
            .is_none()
    );
    assert_eq!(
        kind(&signal(&mut adapter, recorded("PreInvocation"))),
        Some(Kind::Working)
    );
    assert!(
        signal(&mut adapter, recorded("PostInvocation"))
            .changed
            .is_none()
    );
    let stopped = signal(&mut adapter, recorded("Stop"));
    assert_eq!(kind(&stopped), Some(Kind::Idle));
    assert_eq!(stopped.view.finished, 1);
}

#[test]
fn ay3_a_stop_that_reports_an_error_is_error_and_a_stop_with_work_left_is_not_idle() {
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    let mut busy = recorded("Stop");
    busy["fullyIdle"] = json!(false);
    assert!(signal(&mut adapter, busy).changed.is_none());
    let mut failed = recorded("Stop");
    failed["terminationReason"] = json!("ERROR");
    failed["error"] = json!("quota exhausted");
    let folded = signal(&mut adapter, failed);
    assert_eq!(
        folded.changed.map(|s| (s.kind, s.label)),
        Some((Kind::Error, "quota exhausted".into()))
    );
    assert_eq!(
        kind(&signal(&mut adapter, recorded("PreInvocation"))),
        Some(Kind::Working)
    );
}

#[test]
fn ay3_the_terminal_program_status_never_moves_a_hooked_agent() {
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    let program = Status {
        kind: Kind::Idle,
        label: "idle".into(),
        since: 0,
        finished: "0".into(),
        waiting: None,
    };
    assert!(
        adapter
            .observe(Observation::Program {
                status: program,
                blocked: None,
            })
            .changed
            .is_none()
    );
}

#[test]
fn ay3_exit_and_stop_fold_as_every_engine_does() {
    let mut exited = fold();
    assert_eq!(
        kind(&exited.observe(Observation::Exit { code: Some(0) })),
        Some(Kind::Done)
    );
    let mut stopped = fold();
    assert_eq!(
        kind(&stopped.observe(Observation::Stopped)),
        Some(Kind::Done)
    );
    assert!(
        signal(&mut stopped, recorded("PreInvocation"))
            .changed
            .is_none()
    );
}

#[test]
fn ay3_a_delivery_starts_a_turn_only_from_idle() {
    let mut adapter = fold();
    assert_eq!(
        kind(&adapter.observe(Observation::Delivered)),
        Some(Kind::Working)
    );
    assert!(adapter.observe(Observation::Delivered).changed.is_none());
}

#[test]
fn ay3_the_cut_keeps_what_the_readers_read_and_drops_the_rest() {
    let payload = recorded("Stop");
    let cut = cut(&payload);
    assert_eq!(moved_of(&cut), moved_of(&payload));
    assert_eq!(
        see(&cut).and_then(|s| s.conversation.map(str::to_owned)),
        Some(CONVERSATION.into())
    );
    let keys: Vec<_> = cut
        .as_object()
        .unwrap()
        .keys()
        .map(String::as_str)
        .collect();
    assert!(
        keys.iter()
            .all(|key| !matches!(*key, "cwd" | "transcriptPath" | "workspacePaths"))
    );
}

fn moved_of(payload: &Value) -> Option<(Kind, String)> {
    super::hook::moved(None, payload)
}

#[test]
fn a9254a_only_a_pre_invocation_with_words_carries_a_prompt() {
    let payload = recorded("PreInvocation");
    assert_eq!(
        see(&cut(&payload)).and_then(|seen| seen.prompt.map(str::to_owned)),
        Some("Reply with the single word ok. Use no tools.".into())
    );
    let mut empty = payload.clone();
    empty["lastUserInput"] = json!("");
    assert!(see(&empty).unwrap().prompt.is_none());
    assert!(see(&recorded("Stop")).unwrap().prompt.is_none());
}

#[test]
fn ay3_a_session_start_names_its_conversation_and_a_foreign_payload_is_not_agys() {
    let start = recorded("SessionStart");
    let seen = see(&start).unwrap();
    assert!(seen.session_start && seen.conversation == Some(CONVERSATION));
    let mut odd = recorded("SessionStart");
    odd["conversationId"] = json!("../etc");
    assert!(see(&odd).unwrap().conversation.is_none());
    assert!(!owns(&json!({"hook_event_name": "SessionStart"})));
    assert!(see(&json!({"hook_event_name": "SessionStart"})).is_none());
}

#[test]
fn ay4_a_resume_is_acknowledged_by_the_launch_with_the_saved_conversation() {
    let ack = launch_ack(CONVERSATION);
    assert!(crate::registration::is_resume_ack(
        &ack,
        CONVERSATION,
        false
    ));
    assert!(!crate::registration::is_resume_ack(
        &ack,
        "11111111-1111-4111-8111-111111111111",
        false
    ));
    assert!(!crate::registration::is_resume_ack(
        &recorded("SessionStart"),
        CONVERSATION,
        false
    ));
    assert_eq!(cut(&ack), ack);
    let mut adapter = fold();
    assert!(signal(&mut adapter, ack).changed.is_none());
}

#[test]
fn ay4_the_fold_sites_dispatch_to_agy() {
    use crate::models::{Adapter, adapter};
    assert_eq!(adapter(Some("agy")).unwrap(), Adapter::Agy);
    assert!(Adapter::Agy.starting(|| 0).1.status_source.is_hooked());
    assert!(Adapter::Agy.delivers_prompt() && Adapter::Agy.launch_ack(CONVERSATION).is_some());
    assert!(Adapter::Codex.launch_ack(CONVERSATION).is_some());
    assert!(Adapter::ClaudeCode.launch_ack(CONVERSATION).is_none());
}

#[test]
fn ay4_a_claude_code_payload_is_still_read_as_claude_codes() {
    let payload = json!({"hook_event_name": "UserPromptSubmit", "prompt": "hi"});
    assert_eq!(crate::hooks::see(&payload).prompt, Some("hi"));
    assert_eq!(crate::hooks::cut_payload(&payload)["prompt"], "hi");
    assert_eq!(crate::hooks::see(&recorded("Stop")).name, "Stop");
}

#[test]
fn ay1_the_discovery_parser_keeps_tab_lines_and_drops_the_rest() {
    let output = "Fetching available models...\ngemini-4-hydrogen-high\tGemini 4 Hydrogen (High)\n\nnoise\ngemini-4-hydrogen-high\tdup\n\tno id\nid with space\tlabel\n";
    assert_eq!(
        models::parse(output),
        Some(vec![(
            "gemini-4-hydrogen-high".into(),
            "Gemini 4 Hydrogen (High)".into()
        )])
    );
}

#[test]
fn ay1_a_list_the_parser_refuses_leaves_the_builtin_list_in_force() {
    assert_eq!(models::parse("Fetching available models...\n"), None);
    assert_eq!(models::models().len(), 1);
    assert_eq!(engine(), ("agy", "Antigravity"));
}

pub(super) struct Setup {
    root: tempfile::TempDir,
    data: PathBuf,
    cwd: PathBuf,
    pub(super) rup: PathBuf,
    temp: PathBuf,
}

impl Setup {
    pub(super) fn new() -> Self {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().canonicalize().unwrap();
        let (data, cwd, bin, temp) = (
            path.join("data"),
            path.join("agent"),
            path.join("bin"),
            path.join("zz-temp"),
        );
        for dir in [&data, &cwd, &bin, &temp] {
            std::fs::create_dir_all(dir).unwrap();
        }
        let rup = bin.join("rup");
        for program in [&rup, &bin.join("agy")] {
            std::fs::write(program, "#!/bin/sh\n").unwrap();
            std::fs::set_permissions(program, std::fs::Permissions::from_mode(0o755)).unwrap();
        }
        Self {
            root,
            data,
            cwd,
            rup,
            temp,
        }
    }

    pub(super) fn var(&self) -> impl Fn(&str) -> Option<OsString> + use<> {
        let (path, temp) = (self.rup.parent().unwrap().to_owned(), self.temp.clone());
        move |name| match name {
            "PATH" => Some(path.clone().into_os_string()),
            "TMPDIR" => Some(temp.clone().into_os_string()),
            _ => None,
        }
    }

    pub(super) fn request(&self) -> Request<'_> {
        Request {
            data: &self.data,
            id: "7",
            attempt: "3",
            cwd: &self.cwd,
            prompt: None,
            model: None,
            effort: None,
            mcp: true,
            rup: &self.rup,
            resume: None,
            machine: None,
            permission: Permission::Inherit,
            role: Role::Agent,
            extra_dirs: &[],
        }
    }

    /// The launch folder of the one Agent launched.
    pub(super) fn dir(&self) -> PathBuf {
        let mut found = self
            .temp
            .read_dir()
            .unwrap()
            .map(|entry| entry.unwrap().path());
        let dir = found.next().unwrap();
        assert!(found.next().is_none());
        dir
    }
}

pub(super) fn read(path: &Path) -> Value {
    serde_json::from_slice(&std::fs::read(path).unwrap()).unwrap()
}

#[test]
fn sd2_agy_launch_adds_each_dir_to_argv_and_trusted_workspaces() {
    let setup = Setup::new();
    let extra = [
        "/tmp/selective-assets".to_owned(),
        "/tmp/scratch".to_owned(),
    ];
    let request = Request {
        extra_dirs: &extra,
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    let dir = setup.dir();
    let added: Vec<&str> = argv
        .windows(2)
        .filter(|pair| pair[0] == "--add-dir")
        .map(|pair| pair[1].as_str())
        .collect();
    assert_eq!(
        added,
        [
            dir.to_str().unwrap(),
            "/tmp/selective-assets",
            "/tmp/scratch"
        ]
    );
    let at = argv.iter().position(|arg| arg == "--settings").unwrap();
    let settings: Value = serde_json::from_str(&argv[at + 1]).unwrap();
    assert_eq!(
        settings["trustedWorkspaces"],
        json!([setup.cwd, dir, "/tmp/selective-assets", "/tmp/scratch"])
    );
    assert!(settings.get("permissions").is_none());
}

#[test]
fn ay2_a_start_carries_its_launch_folder_agent_id_and_path() {
    let setup = Setup::new();
    let (argv, env) = launch_with(setup.var(), &setup.request()).unwrap();
    let dir = setup.dir();
    assert!(argv[0].ends_with("/bin/agy"));
    assert_eq!(
        argv[1..3],
        ["--add-dir".to_owned(), dir.to_string_lossy().into_owned()]
    );
    let settings: Value = serde_json::from_str(&argv[4]).unwrap();
    assert_eq!(argv[3], "--settings");
    assert_eq!(settings["trustedWorkspaces"], json!([setup.cwd, dir]));
    assert_eq!(argv.len(), 5);
    assert_eq!(env["ROUNDUP_AGENT_ID"], "7");
    assert!(env["PATH"].starts_with(setup.rup.parent().unwrap().to_str().unwrap()));
}

#[test]
fn ay2_the_hooks_run_rup_signal_with_the_attempt_and_answer_json() {
    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let hooks = read(&setup.dir().join(".agents/hooks.json"));
    let events = hooks["roundup"].as_object().unwrap();
    assert_eq!(
        events.keys().collect::<Vec<_>>(),
        [
            "SessionStart",
            "PreInvocation",
            "Stop",
            "PreToolUse",
            "PostToolUse"
        ]
    );
    let command = events["Stop"][0]["command"].as_str().unwrap();
    assert_eq!(
        command,
        format!(
            "ROUNDUP_ATTEMPT=3 {} signal 7 2>/dev/null; echo '{{}}'",
            setup.rup.display()
        )
    );
}

#[test]
fn ay2_mcp_on_adds_the_roundup_server_and_off_adds_none() {
    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let dir = setup.dir();
    assert_eq!(
        read(&dir.join(".agents/plugins.json")),
        json!({"entries": [
            {"path": ".agents/plugins"},
            {"path": ".agents/moo", "include_only": ["hope", "hunch", "hold", "sound", "structure", "craft", "design"]}
        ]})
    );
    let config = read(&dir.join(".agents/plugins/roundup/mcp_config.json"));
    assert_eq!(config["mcpServers"]["roundup"]["args"], json!(["mcp", "7"]));
    assert_eq!(config["mcpServers"]["roundup"]["command"], json!(setup.rup));
    launch_with(
        setup.var(),
        &Request {
            mcp: false,
            ..setup.request()
        },
    )
    .unwrap();
    assert!(!dir.join(".agents/plugins/roundup").exists());
    assert_eq!(
        read(&dir.join(".agents/plugins.json")),
        json!({"entries": [
            {"path": ".agents/moo", "include_only": ["hope", "hunch", "hold", "sound", "structure", "craft", "design"]}
        ]})
    );
    assert!(dir.join(".agents/hooks.json").exists());
}

#[test]
fn ay2_the_model_conversation_and_prompt_ride_the_argv() {
    let setup = Setup::new();
    let request = Request {
        model: Some("gemini-4-hydrogen-low"),
        resume: Some(CONVERSATION),
        prompt: Some("-fix it"),
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    assert_eq!(
        argv[5..],
        [
            "--model",
            "gemini-4-hydrogen-low",
            "--conversation",
            CONVERSATION,
            "--prompt-interactive=-fix it",
        ]
    );
    let bad = Request {
        resume: Some("../x"),
        ..setup.request()
    };
    assert_eq!(
        launch_with(setup.var(), &bad).unwrap_err().code,
        code::INVALID_PARAMS
    );
}

#[test]
fn ay2_a_machine_start_a_cwd_the_folder_does_not_sort_after_and_a_symlink_are_refused() {
    let setup = Setup::new();
    let machine = Request {
        machine: Some("lab"),
        ..setup.request()
    };
    assert!(
        launch_with(setup.var(), &machine)
            .unwrap_err()
            .message
            .contains("lab")
    );
    let late = setup.root.path().canonicalize().unwrap().join("zz-temp~");
    std::fs::create_dir(&late).unwrap();
    let request = Request {
        cwd: &late,
        ..setup.request()
    };
    let err = launch_with(setup.var(), &request).unwrap_err();
    assert!(err.message.contains("first sorted workspace"));
    assert!(setup.temp.read_dir().unwrap().next().is_none());
    launch_with(setup.var(), &setup.request()).unwrap();
    let (launched, target) = (setup.dir(), setup.root.path().join("elsewhere"));
    std::fs::create_dir(&target).unwrap();
    std::fs::remove_dir_all(&launched).unwrap();
    std::os::unix::fs::symlink(&target, &launched).unwrap();
    let err = launch_with(setup.var(), &setup.request()).unwrap_err();
    assert!(err.message.contains("symlink"));
    assert!(target.read_dir().unwrap().next().is_none());
}

#[test]
fn ay2_the_bin_comes_from_the_roundup_override_and_a_missing_one_is_refused() {
    let setup = Setup::new();
    let own = setup.rup.parent().unwrap().join("my-agy");
    std::fs::copy(setup.rup.parent().unwrap().join("agy"), &own).unwrap();
    let var = |name: &str| (name == "ROUNDUP_AGY_BIN").then(|| own.clone().into_os_string());
    assert_eq!(launch::bin(var), own.as_os_str());
    assert_eq!(launch::bin(|_| Some(OsString::new())), "agy");
    let none = |name: &str| (name == "PATH").then(|| OsString::from("/nonexistent"));
    let err = launch_with(none, &setup.request()).unwrap_err();
    assert!(err.message.contains("agy") && err.message.contains("ROUNDUP_AGY_BIN"));
}

#[test]
fn ay2_discard_removes_the_launch_folder_and_nothing_beside_it() {
    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let neighbour = setup.temp.join("keep");
    std::fs::create_dir(&neighbour).unwrap();
    let other = Request {
        id: "8",
        ..setup.request()
    };
    launch_with(setup.var(), &other).unwrap();
    launch::discard_with(setup.var(), &setup.data, "7").unwrap();
    let left: Vec<_> = setup
        .temp
        .read_dir()
        .unwrap()
        .map(|e| e.unwrap().file_name())
        .collect();
    assert_eq!(left.len(), 2);
    assert!(
        neighbour.exists()
            && left
                .iter()
                .any(|name| name.to_string_lossy().ends_with("-8"))
    );
    launch::discard_with(setup.var(), &setup.data, "7").unwrap();
}

#[test]
fn ay5_a_tier_name_starts_its_gemini_model_at_the_resolved_effort() {
    let cases = [
        ("sonnet", Some("medium"), "gemini-4-hydrogen-medium"),
        ("sonnet", Some("xhigh"), "gemini-4-hydrogen-high"),
        ("haiku", Some("low"), "gemini-3.8-flash-low"),
        ("haiku", None, "gemini-3.8-flash-medium"),
        ("opus", Some("xhigh"), "gemini-4-neon-xhigh"),
        ("opus", Some("high"), "gemini-4-neon-high"),
    ];
    for (tier, effort, id) in cases {
        let setup = Setup::new();
        let request = Request {
            model: Some(tier),
            effort,
            ..setup.request()
        };
        let (argv, _) = launch_with(setup.var(), &request).unwrap();
        assert_eq!(argv[5..], ["--model", id], "{tier} at {effort:?}");
    }
}

#[test]
fn ay5_a_listed_model_id_passes_through_as_given() {
    let setup = Setup::new();
    let request = Request {
        model: Some("gemini-4-neon-low"),
        effort: Some("high"),
        ..setup.request()
    };
    let (argv, _) = launch_with(setup.var(), &request).unwrap();
    assert_eq!(argv[5..], ["--model", "gemini-4-neon-low"]);
}

pub(super) fn osc_observation(raw: &str) -> Observation {
    use base64::Engine;
    let body = raw.strip_prefix("7501;").expect("OSC 7501 prefix");
    let mut kind = None;
    let mut blocked = None;
    let mut label = String::new();
    for pair in body.split(':') {
        let Some((key, value)) = pair.split_once('=') else {
            continue;
        };
        match key {
            "state" => {
                kind = Some(match value {
                    "idle" => Kind::Idle,
                    "working" => Kind::Working,
                    "done" => Kind::Done,
                    "blocked" => Kind::NeedsYou,
                    "error" => Kind::Error,
                    other => panic!("unexpected OSC 7501 state {other}"),
                });
            }
            "kind" => {
                blocked = Some(match value {
                    "permission" => terminal::BlockedKind::Permission,
                    "question" => terminal::BlockedKind::Question,
                    "auth" => terminal::BlockedKind::Auth,
                    other => panic!("unexpected OSC 7501 kind {other}"),
                });
            }
            "msg" => {
                let bytes = base64::engine::general_purpose::STANDARD
                    .decode(value)
                    .expect("valid base64 msg");
                label = String::from_utf8(bytes).expect("utf8 msg");
            }
            _ => {}
        }
    }
    Observation::Program {
        status: Status {
            kind: kind.expect("OSC 7501 state"),
            label,
            since: 1,
            finished: "0".into(),
            waiting: None,
        },
        blocked,
    }
}

pub(super) fn replay(recorded: &str) -> (Vec<(Kind, String)>, u64) {
    let events: Vec<Value> = serde_json::from_str(recorded).unwrap();
    let mut adapter = fold();
    let mut transitions = Vec::new();
    let mut finished = 0;
    for entry in events {
        let folded = if let Some(osc) = entry.get("osc").and_then(Value::as_str) {
            adapter.observe(osc_observation(osc))
        } else {
            signal(&mut adapter, entry["hook"].clone())
        };
        finished = folded.view.finished;
        if let Some(status) = folded.changed {
            transitions.push((status.kind, status.label));
        }
    }
    (transitions, finished)
}

#[test]
fn ay7_permission_and_ask_question_prompts_set_needs_you_and_clear_on_answer() {
    let (permission, finished) = replay(include_str!("recorded/permission_prompt.json"));
    assert_eq!(
        permission,
        vec![
            (Kind::Working, "working".into()),
            (Kind::NeedsYou, "Approve Bash: echo probe-bypass-ok".into()),
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 1);

    let (question, finished) = replay(include_str!("recorded/ask_question.json"));
    assert_eq!(
        question,
        vec![
            (Kind::Working, "working".into()),
            (Kind::NeedsYou, "Which color should we use?".into()),
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 1);

    let (cancelled, finished) = replay(include_str!("recorded/permission_cancelled.json"));
    assert_eq!(
        cancelled,
        vec![
            (Kind::Working, "working".into()),
            (Kind::NeedsYou, "Approve Bash: echo probe-bypass-ok".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 0);

    // A late PreInvocation draining from the Spool after a permission prompt arrived keeps
    // `needs-you` open until agy emits `state=working`.
    let mut adapter = fold();
    let prompt = osc_observation(
        "7501;state=blocked:kind=permission:app=antigravity:msg=QXBwcm92ZSBCYXNoOiBlY2hvIHByb2JlLWJ5cGFzcy1vaw==",
    );
    assert_eq!(kind(&adapter.observe(prompt)), Some(Kind::NeedsYou));
    assert!(
        signal(&mut adapter, recorded("PreInvocation"))
            .changed
            .is_none()
    );
    assert_eq!(
        kind(&adapter.observe(osc_observation("7501;state=working:app=antigravity"))),
        Some(Kind::Working)
    );
}

#[test]
fn ay7_routine_work_startup_auth_flash_and_unreadable_labels_never_raise_needs_you() {
    let (routine, finished) = replay(include_str!("recorded/routine_tool.json"));
    assert_eq!(
        routine,
        vec![
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 1);

    // Startup's transient `state=blocked:kind=auth` must not raise needs-you, while the real
    // ask_question prompt during the turn still does.
    let (with_flash, finished) = replay(include_str!("recorded/startup_auth_flash.json"));
    assert_eq!(
        with_flash,
        vec![
            (Kind::Working, "working".into()),
            (Kind::NeedsYou, "Pick one?".into()),
            (Kind::Working, "working".into()),
            (Kind::Idle, "idle".into()),
        ]
    );
    assert_eq!(finished, 1);

    // NY4: a non-empty unreadable `needs-you` label leaves the Status as it was (empty/blank
    // `msg` gets a readable fallback label under AY12).
    let mut adapter = fold();
    signal(&mut adapter, recorded("PreInvocation"));
    for bad in ["{}", "[]", "..."] {
        let status = Status {
            kind: Kind::NeedsYou,
            label: bad.into(),
            since: 1,
            finished: "0".into(),
            waiting: None,
        };
        assert!(
            adapter
                .observe(Observation::Program {
                    status,
                    blocked: Some(terminal::BlockedKind::Permission),
                })
                .changed
                .is_none(),
            "unreadable label {bad:?} must not set needs-you"
        );
    }
}

#[test]
fn ay7_launch_enables_osc7501_only_when_unset() {
    let setup = Setup::new();
    let (_, env) = launch_with(setup.var(), &setup.request()).unwrap();
    assert_eq!(env.get("AGY_CLI_OSC7501").map(String::as_str), Some("on"));

    let base = setup.var();
    let custom = |name: &str| match name {
        "AGY_CLI_OSC7501" => Some(OsString::from("off")),
        other => base(other),
    };
    let (_, env) = launch_with(custom, &setup.request()).unwrap();
    assert!(!env.contains_key("AGY_CLI_OSC7501"));
}

fn tree_bytes(root: &Path) -> std::collections::BTreeMap<PathBuf, Vec<u8>> {
    fn visit(root: &Path, dir: &Path, out: &mut std::collections::BTreeMap<PathBuf, Vec<u8>>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                out.insert(path.strip_prefix(root).unwrap().to_owned(), Vec::new());
                visit(root, &path, out);
            } else {
                out.insert(
                    path.strip_prefix(root).unwrap().to_owned(),
                    std::fs::read(&path).unwrap(),
                );
            }
        }
    }
    let mut out = std::collections::BTreeMap::new();
    visit(root, root, &mut out);
    out
}

#[test]
fn ay6_launch_bundles_moo_and_user_install_wins() {
    let setup = Setup::new();
    let home = setup.root.path().canonicalize().unwrap().join("home");
    let gemini = home.join(".gemini");
    let user_plugins = gemini.join("config/plugins");
    // User installs: hope (enabled by default), hold (enabled via config.json),
    // hunch (disabled via config.json), sound (disabled via manifest).
    for (dir_name, manifest) in [
        ("hope", json!({"name": "hope", "version": "99.0.0"})),
        (
            "hold",
            json!({"name": "hold", "version": "99.0.0", "disabled": true}),
        ),
        ("hunch", json!({"name": "hunch", "version": "99.0.0"})),
        (
            "sound",
            json!({"name": "sound", "version": "99.0.0", "disabled": true}),
        ),
        (
            "structure",
            json!({"name": "structure", "version": "99.0.0", "disabled": true}),
        ),
    ] {
        let dir = user_plugins.join(dir_name).join(".antigravity-plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("plugin.json"), manifest.to_string()).unwrap();
    }
    std::fs::write(
        gemini.join("config/config.json"),
        json!({"plugins": {"hold": {"enabled": true}, "hunch": {"enabled": false}}}).to_string(),
    )
    .unwrap();
    std::fs::write(gemini.join("opaque.bin"), b"\xff\0keep").unwrap();
    std::fs::write(setup.cwd.join("project.txt"), b"keep\0project").unwrap();

    let gemini_before = tree_bytes(&gemini);
    let cwd_before = tree_bytes(&setup.cwd);

    // Without HOME: all five bundled plugins materialize with pinned versions and hooks.
    launch_with(setup.var(), &setup.request()).unwrap();
    let dir = setup.dir();
    for &(name, version) in &crate::plugins::PLUGINS {
        let manifest = read(
            &dir.join(".agents/moo")
                .join(name)
                .join(".antigravity-plugin/plugin.json"),
        );
        assert_eq!(manifest["name"], name);
        assert_eq!(manifest["version"], version);
    }
    assert!(dir.join(".agents/moo/hope/hooks.json").is_file());
    assert!(dir.join(".agents/moo/hunch/hooks.json").is_file());
    assert!(dir.join(".agents/moo/hold/rules/AGENTS.md").is_file());
    assert!(
        dir.join(".agents/moo/sound/skills/prime/SKILL.md")
            .is_file()
    );

    // With HOME: enabled user installs (hope, hold) win; disabled ones (hunch, sound) and the rest stay bundled.
    let path_env = setup.rup.parent().unwrap().to_owned();
    let temp_env = setup.temp.clone();
    let home_env = home.clone();
    let var_with_home = move |name: &str| match name {
        "PATH" => Some(path_env.clone().into_os_string()),
        "TMPDIR" => Some(temp_env.clone().into_os_string()),
        "HOME" => Some(home_env.clone().into_os_string()),
        _ => None,
    };
    launch_with(&var_with_home, &setup.request()).unwrap();
    assert_eq!(
        read(&dir.join(".agents/plugins.json")),
        json!({"entries": [
            {"path": ".agents/plugins"},
            {"path": ".agents/moo", "include_only": ["hunch", "sound", "structure", "craft", "design"]}
        ]})
    );
    assert!(!dir.join(".agents/moo/hope").exists());
    assert!(!dir.join(".agents/moo/hold").exists());
    assert!(
        dir.join(".agents/moo/hunch/.antigravity-plugin/plugin.json")
            .is_file()
    );
    assert!(
        dir.join(".agents/moo/sound/.antigravity-plugin/plugin.json")
            .is_file()
    );

    // Discard removes the launch folder and leaves ~/.gemini and cwd byte-identical.
    launch::discard_with(&var_with_home, &setup.data, "7").unwrap();
    assert!(!dir.exists());
    assert_eq!(tree_bytes(&gemini), gemini_before);
    assert_eq!(tree_bytes(&setup.cwd), cwd_before);

    // When all seven plugins are user-enabled and MCP is off, no plugins.json is written.
    for name in ["craft", "design"] {
        let dir = user_plugins.join(name).join(".antigravity-plugin");
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(
            dir.join("plugin.json"),
            json!({"name": name, "version": "99.0.0"}).to_string(),
        )
        .unwrap();
    }
    std::fs::write(
        gemini.join("config/config.json"),
        json!({"plugins": {
            "hope": {"enabled": true},
            "hunch": {"enabled": true},
            "hold": {"enabled": true},
            "sound": {"enabled": true},
            "structure": {"enabled": true},
            "craft": {"enabled": true},
            "design": {"enabled": true}
        }})
        .to_string(),
    )
    .unwrap();
    launch_with(
        &var_with_home,
        &Request {
            mcp: false,
            ..setup.request()
        },
    )
    .unwrap();
    assert!(!dir.join(".agents/plugins.json").exists());
    assert!(!dir.join(".agents/moo").exists());
}

#[test]
fn sks1_agy_loads_the_structure_plugin() {
    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let dir = setup.dir();
    assert!(
        dir.join(".agents/moo/structure/skills/sketch/SKILL.md")
            .is_file()
    );
    assert!(
        read(&dir.join(".agents/plugins.json"))["entries"]
            .to_string()
            .contains("structure")
    );
}

#[test]
fn ay6_recorded_session_lists_moo_skills_and_runs_hope_hook() {
    let skills = include_str!("recorded/moo_skills.txt");
    for (plugin, skill) in [
        ("hold", "grasp:"),
        ("hope", "intent:"),
        ("hunch", "brief:"),
        ("sound", "prime:"),
    ] {
        assert!(
            skills.contains(&format!(
                ".agents/moo/{plugin}/skills · From /tmp/roundup-agy/.agents/moo/{plugin}"
            )),
            "missing {plugin} header in recorded /skills"
        );
        assert!(
            skills.contains(skill),
            "missing {skill} under {plugin} in recorded /skills"
        );
    }

    let hooks: Vec<Value> = serde_json::from_str(include_str!("recorded/moo_hooks.json")).unwrap();
    assert!(hooks.len() >= 2);
    assert!(hooks.iter().any(|entry| {
        entry["type"] == "SYSTEM_MESSAGE"
            && entry["content"].as_str().is_some_and(|text| {
                text.contains("injected by a PreInvocation hook:")
                    && text.contains("Turn to the user only for what nothing in reach settles.")
            })
    }));
    assert!(hooks.iter().any(|entry| {
        entry["type"] == "SYSTEM_MESSAGE"
            && entry["content"]
                .as_str()
                .is_some_and(|text| text.contains("# Auto memory ("))
    }));
    assert!(hooks.iter().any(|entry| {
        entry["type"] == "SYSTEM_MESSAGE"
            && entry["content"]
                .as_str()
                .is_some_and(|text| text.contains("Keep the user's open asks in an Asks list"))
    }));
}

#[test]
fn ay2_the_launch_folder_holds_the_brief_as_an_always_on_rule() {
    let setup = Setup::new();
    for (role, mcp) in [(Role::Agent, false), (Role::Door, true)] {
        launch_with(
            setup.var(),
            &Request {
                role,
                mcp,
                ..setup.request()
            },
        )
        .unwrap();
        assert_eq!(
            std::fs::read_to_string(setup.dir().join(".agents/rules/roundup.md")).unwrap(),
            format!(
                "---\ntrigger: always_on\n---\n{}{}",
                crate::brief::text(role, mcp),
                if mcp { super::launch::CLI_FALLBACK } else { "" }
            ),
            "{role:?}"
        );
    }
}
