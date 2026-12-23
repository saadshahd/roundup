use serde_json::{Value, json};

fn report(patch: Value) -> Value {
    let mut params = json!({
        "id": "1", "key": "k", "delivery": "d",
        "target": {"id": "t", "revision": "1"},
        "result": "done", "next": "", "state": "reported",
        "check": {"kind": "unsupported", "source": "none"},
    });
    params
        .as_object_mut()
        .unwrap()
        .extend(patch.as_object().unwrap().clone());
    params
}

fn refused(params: Value) -> String {
    rpc::params::<contracts::message::ReportParams>(params)
        .unwrap_err()
        .message
}

#[test]
fn ax11690a_a_long_caveat_names_its_field_and_cap() {
    assert_eq!(
        refused(report(json!({"caveats": ["c".repeat(1025)]}))),
        "invalid params: caveats[0] must be at most 1024 bytes"
    );
}

#[test]
fn ax11690a_a_long_result_names_its_field_and_cap() {
    assert_eq!(
        refused(report(json!({"result": "r".repeat(8193)}))),
        "invalid params: result must be at most 8192 bytes"
    );
    assert_eq!(
        refused(report(json!({"result": ""}))),
        "invalid params: result must not be empty"
    );
}
