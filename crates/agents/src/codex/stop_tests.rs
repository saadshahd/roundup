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
