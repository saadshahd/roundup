use contracts::{Kind, Status};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

use super::hook::MISSED_STOP_MS;
use super::starting;
use super::tests::{kind, recorded, signal};
use crate::{Observation, StopRead, StopTurn};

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

fn run_stop_hook(reply: &str) -> (String, String) {
    use super::launch::launch_with;
    use super::tests::{Setup, read};
    use std::io::Write;

    let setup = Setup::new();
    launch_with(setup.var(), &setup.request()).unwrap();
    let hooks = read(&setup.dir().join(".agents/hooks.json"));
    assert_eq!(hooks["roundup"]["Stop"][0]["timeout"], 60);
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

#[test]
fn ah5_only_a_turns_first_model_call_is_the_users_submit() {
    use crate::Observation;
    use crate::agent::fold::Facts;
    let recorded: Value = serde_json::from_str(include_str!("recorded/later_calls.json")).unwrap();
    for (run, calls) in recorded.as_object().unwrap() {
        for payload in calls.as_array().unwrap() {
            if payload["hookEventName"] != "PreInvocation" {
                continue;
            }
            let facts = Facts::of(&Observation::Signal(super::cut(payload)));
            let first = payload["invocationNum"] == 0;
            assert_eq!(facts.user_submit, first, "{run}: {payload}");
            assert!(facts.prompt, "{run}: every model call still starts work");
        }
    }
}

#[test]
fn hu140_an_agy_agent_with_own_work_gets_quiet() {
    let mut adapter = super::tests::fold();
    super::tests::signal(&mut adapter, recorded("PreInvocation"));
    let mut busy = recorded("Stop");
    busy["fullyIdle"] = json!(false);
    let folded = super::tests::signal(&mut adapter, busy);
    let status = folded.view.status.expect("a status");
    assert_eq!(status.kind, contracts::Kind::Working);
    assert!(status.waiting.is_none());
}

#[test]
fn ay26_a_turn_whose_stop_hook_was_lost_still_ends() {
    let now = Arc::new(AtomicI64::new(1));
    let clock = Arc::clone(&now);
    let mut adapter = starting(move || clock.load(Ordering::SeqCst)).0;
    let done = || Observation::Program {
        status: Status {
            kind: Kind::Done,
            label: "done".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        },
        blocked: None,
    };
    signal(&mut adapter, recorded("PreInvocation"));
    adapter.observe(done());
    let mut busy = recorded("Stop");
    busy["fullyIdle"] = json!(false);
    signal(&mut adapter, busy);
    now.fetch_add(MISSED_STOP_MS, Ordering::SeqCst);
    assert_eq!(kind(&adapter.observe(Observation::Tick)), None);

    let told = adapter.observe(done());
    assert_eq!(kind(&told), None);
    now.store(told.view.next_due.unwrap() - 1, Ordering::SeqCst);
    assert_eq!(kind(&adapter.observe(Observation::Tick)), None);
    now.fetch_add(1, Ordering::SeqCst);
    let ended = adapter.observe(Observation::Tick);
    assert_eq!(kind(&ended), Some(Kind::Idle));
    assert_eq!(ended.view.finished, 1);
    assert_eq!(signal(&mut adapter, recorded("Stop")).view.finished, 1);
}

fn recorded_quota_stop() -> Value {
    let recorded: Value = serde_json::from_str(include_str!("recorded/later_calls.json")).unwrap();
    recorded
        .as_object()
        .unwrap()
        .values()
        .flat_map(|calls| calls.as_array().unwrap())
        .find(|payload| {
            payload["error"]
                .as_str()
                .is_some_and(|why| why.contains("RESOURCE_EXHAUSTED (code 429)"))
        })
        .cloned()
        .expect("a recorded quota stop")
}

#[test]
fn ar14_the_recorded_resource_exhausted_stop_is_a_quota_exhaustion() {
    let stop = recorded_quota_stop();
    assert_eq!(
        super::quota_exhausted(&stop, 1_000),
        Some(1_000 + 5 * 60 * 60 * 1000)
    );
}

#[test]
fn ar14_a_stop_without_resource_exhausted_is_not_a_quota_exhaustion() {
    let mut other = recorded_quota_stop();
    other["error"] = json!("generating and executing: transport error (HTTP 500)");
    assert_eq!(super::quota_exhausted(&other, 1_000), None);
    assert_eq!(
        super::quota_exhausted(&super::tests::recorded("Stop"), 1_000),
        None
    );
}
