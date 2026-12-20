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
        assert_eq!(super::read_stop(&payload), StopRead::Malformed, "{field}");
    }
    let mut payload = recorded("Stop");
    payload["continuationActive"] = json!("yes");
    assert_eq!(super::read_stop(&payload), StopRead::Malformed);
    payload = recorded("Stop");
    payload["conversationId"] = json!("not-a-uuid");
    assert_eq!(super::read_stop(&payload), StopRead::Malformed);

    payload = recorded("Stop");
    payload["terminationReason"] = json!("ERROR");
    assert_eq!(super::read_stop(&payload), StopRead::Off);
    assert_eq!(super::read_stop(&recorded("PreInvocation")), StopRead::Off);
}
