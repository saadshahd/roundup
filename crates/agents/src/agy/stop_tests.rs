use serde_json::{Value, json};

use super::tests::recorded;
use crate::{StopRead, StopTurn};

fn continued() -> Value {
    serde_json::from_str(include_str!("recorded/stop_continued.json")).unwrap()
}

fn turn(read: StopRead) -> StopTurn {
    match read {
        StopRead::Turn(turn) => turn,
        other => panic!("not a turn: {other:?}"),
    }
}

#[test]
fn ah1_ah2_agy_reads_its_recorded_stops_and_continues_with_the_reason() {
    let first = turn(super::read_stop(&recorded("Stop")));
    let next = turn(super::read_stop(&continued()));
    assert_eq!(first.turn, "ec0c9c1a-5b7e-4d3a-9f2e-1d6a7b8c9d01");
    assert_eq!(next.turn, first.turn);
    assert!(!first.continued && next.continued);
    assert_eq!(
        (first.block)("hi"),
        json!({"decision": "continue", "reason": "hi"})
    );
}

#[test]
fn ah3_a_stop_without_its_fields_is_malformed_and_others_hand_nothing() {
    for field in ["continuationActive", "conversationId"] {
        let mut payload = recorded("Stop");
        payload.as_object_mut().unwrap().remove(field);
        assert!(
            matches!(super::read_stop(&payload), StopRead::Malformed),
            "{field}"
        );
    }
    let mut payload = recorded("Stop");
    payload["continuationActive"] = json!("yes");
    assert!(matches!(super::read_stop(&payload), StopRead::Malformed));
    payload = recorded("Stop");
    payload["conversationId"] = json!("not-a-uuid");
    assert!(matches!(super::read_stop(&payload), StopRead::Malformed));

    payload = recorded("Stop");
    payload["terminationReason"] = json!("ERROR");
    assert!(matches!(super::read_stop(&payload), StopRead::Off));
    assert!(matches!(
        super::read_stop(&recorded("PreInvocation")),
        StopRead::Off
    ));
}

/// Runs the launched Stop hook in `sh` against a `rup` that logs each call and answers `reply`.
fn run_stop_hook(reply: &str) -> (String, String) {
    use super::launch::launch_with;
    use super::tests::{Setup, read};
    use std::io::Write;

    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let hooks = read(&setup.dir().join(".agents/hooks.json"));
    let command = hooks["roundup"]["Stop"][0]["command"]
        .as_str()
        .unwrap()
        .to_owned();
    let log = setup.rup.with_file_name("calls");
    std::fs::write(
        &setup.rup,
        format!(
            "#!/bin/sh\nprintf '%s %s %s <%s>\\n' \"$ROUNDUP_ATTEMPT\" \"$1\" \"$2\" \"$(cat)\" >> '{}'\n\
             [ \"$1\" = signal ] && printf 'noise'\n[ \"$1\" = stop-handover ] && printf '%s' '{reply}'\nexit 0\n",
            log.display()
        ),
    )
    .unwrap();
    let mut child = std::process::Command::new("sh")
        .args(["-c", &command])
        .stdin(std::process::Stdio::piped())
        .stdout(std::process::Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(br#"{"a":"it's $x"}"#)
        .unwrap();
    let out = child.wait_with_output().unwrap();
    (
        String::from_utf8(out.stdout).unwrap(),
        std::fs::read_to_string(log).unwrap(),
    )
}

#[test]
fn ah4_the_stop_hook_signals_then_answers_with_the_hand_over() {
    let (out, calls) = run_stop_hook(r#"{"decision":"continue","reason":"hi"}"#);
    assert_eq!(out, r#"{"decision":"continue","reason":"hi"}"#);
    assert_eq!(
        calls,
        "3 signal 7 <{\"a\":\"it's $x\"}>\n3 stop-handover 7 <{\"a\":\"it's $x\"}>\n"
    );
    assert_eq!(run_stop_hook("").0, "{}");
}
