use std::os::unix::fs::PermissionsExt;

use serde_json::{Value, json};

use super::launch::{Request, hook_hash, launch_with};
use crate::{Role, StopRead, StopTurn};

fn recorded(continued: bool) -> Value {
    serde_json::from_str(if continued {
        include_str!("recorded/stop_continued.json")
    } else {
        include_str!("recorded/stop.json")
    })
    .unwrap()
}

fn turn(read: StopRead) -> StopTurn {
    match read {
        StopRead::Turn(turn) => turn,
        other => panic!("not a turn: {other:?}"),
    }
}

pub(super) fn launch_argv() -> Vec<String> {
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
    for name in ["hope", "hunch", "hold"] {
        std::fs::create_dir_all(home.join("plugins/cache/moo-md").join(name)).unwrap();
    }
    let data = root.join("data");
    let request = Request {
        data: &data,
        id: "7",
        attempt: "3",
        cwd: &cwd,
        prompt: None,
        model: None,
        effort: None,
        mcp: false,
        reports: true,
        role: Role::Agent,
        rup: &rup,
        resume: None,
        machine: None,
    };
    let var = move |name: &str| match name {
        "ROUNDUP_CODEX_BIN" => Some(bin.clone().into()),
        "PATH" => Some("/usr/bin".into()),
        "CODEX_HOME" => Some(home.clone().into()),
        _ => None,
    };
    launch_with(var, &request).unwrap().0
}

#[test]
fn ch1_the_launch_wires_the_stop_hook_with_its_trust() {
    let argv = launch_argv();
    let signal = argv
        .iter()
        .find_map(|arg| {
            arg.strip_prefix("hooks.UserPromptSubmit=[{hooks=[{type=\"command\",command=")
        })
        .and_then(|rest| rest.split_once(",timeout"))
        .map(|(command, _)| serde_json::from_str::<String>(command).unwrap())
        .unwrap();
    let rup = signal.split_once(" signal ").unwrap().0;
    let command = serde_json::to_string(&format!(
        "p=$(cat); printf '%s' \"$p\" | {rup} signal \"$ROUNDUP_AGENT_ID\" >/dev/null 2>&1; \
         printf '%s' \"$p\" | {rup} stop-handover \"$ROUNDUP_AGENT_ID\""
    ))
    .unwrap();
    assert!(
        argv.contains(&format!(
            "hooks.Stop=[{{hooks=[{{type=\"command\",command={command},timeout=60}}]}}]"
        )),
        "{argv:?}"
    );
    let trust = argv
        .iter()
        .find(|arg| arg.starts_with("hooks.state="))
        .unwrap();
    assert!(trust.contains(&format!(
        "\"/<session-flags>/config.toml:stop:0:0\"={{trusted_hash=\"{}\"}}",
        hook_hash("stop", &command, 60)
    )));
}

#[test]
fn ch1_ch5_codex_reads_its_recorded_stop_payloads() {
    let first = turn(super::read_stop(&recorded(false)));
    let next = turn(super::read_stop(&recorded(true)));
    assert_eq!(first.turn, "00000000-0000-4000-8000-000000000002");
    assert_eq!(next.turn, first.turn);
    assert!(!first.continued && next.continued);
    assert_eq!(
        (first.block)("hi"),
        json!({"decision": "block", "reason": "hi"})
    );

    for field in ["stop_hook_active", "turn_id"] {
        let mut payload = recorded(false);
        payload.as_object_mut().unwrap().remove(field);
        assert!(
            matches!(super::read_stop(&payload), StopRead::Malformed),
            "{field}"
        );
    }
    let mut payload = recorded(false);
    payload["stop_hook_active"] = json!("yes");
    assert!(matches!(super::read_stop(&payload), StopRead::Malformed));
    payload["hook_event_name"] = json!("UserPromptSubmit");
    assert!(matches!(super::read_stop(&payload), StopRead::Off));
}

#[test]
fn ch7_an_interrupted_continued_turn_sends_no_stop_and_the_next_stop_is_a_new_turn() {
    let recorded: Vec<Value> =
        serde_json::from_str(include_str!("recorded/interrupted.json")).unwrap();
    let events: Vec<&str> = recorded
        .iter()
        .map(|payload| payload["hook_event_name"].as_str().unwrap())
        .collect();
    assert_eq!(
        events,
        ["UserPromptSubmit", "Stop", "UserPromptSubmit", "Stop"]
    );
    let handed = turn(super::read_stop(&recorded[1]));
    let next = turn(super::read_stop(&recorded[3]));
    assert!(!handed.continued && !next.continued);
    assert_ne!(next.turn, handed.turn);
    assert_eq!(
        crate::hooks::see(&recorded[2]).prompt,
        Some("Reply with the single word mine.")
    );
}

#[tokio::test]
async fn r8883h_a_codex_without_hooks_gives_up_its_kept_order_when_it_says_done() {
    let (_dir, _bus, shared) = crate::tests::shared_over_temp_dir(std::sync::Arc::new(|| 0));
    let id = shared
        .rail()
        .insert(contracts::agent::NodeKind::Workstream, "team", None, None)
        .unwrap()
        .id
        .clone();
    let agent = crate::rail::agent_id(&id).unwrap();
    let attempt = {
        let mut rail = shared.rail();
        rail.keep_first_order(agent, Some("port the parser"))
            .unwrap();
        rail.allocate_attempt(agent).unwrap()
    };
    shared.mark_starting(&id, attempt.clone());
    let (clock, run_attempt) = (std::sync::Arc::clone(&shared.clock), attempt.clone());
    shared
        .finish_starting_on_core(&id, &attempt, move |named| {
            crate::agent::Run::starting(
                crate::models::Adapter::Codex,
                clock,
                run_attempt,
                "term-codex".into(),
                "/".into(),
                Some("port the parser".into()),
                true,
                named,
            )
        })
        .await
        .unwrap();
    let says = |kind| {
        let seen = crate::Observation::Program {
            status: contracts::Status {
                kind,
                label: format!("{kind:?}"),
                since: 0,
                finished: "0".into(),
                waiting: None,
            },
            blocked: None,
        };
        shared
            .observe(contracts::Actor::daemon(), &id, &attempt, seen)
            .unwrap();
        shared.rail().spawn_prompt(agent).unwrap()
    };

    for kind in [
        contracts::Kind::Idle,
        contracts::Kind::Working,
        contracts::Kind::Idle,
    ] {
        assert_eq!(says(kind).as_deref(), Some("port the parser"), "{kind:?}");
    }
    says(contracts::Kind::Working);
    assert_eq!(says(contracts::Kind::Done), None);
}
