use contracts::message::ReportParams;
use rpc::code;
use serde_json::{Value, json};

fn report(extra: Value) -> Value {
    let mut report = json!({
        "key": "k",
        "target": {"id": "t", "revision": "1"},
        "result": "done", "next": "", "state": "reported",
        "check": {"kind": "unsupported", "source": "none"},
    });
    report
        .as_object_mut()
        .unwrap()
        .extend(extra.as_object().unwrap().clone());
    report
}

fn refused(extra: Value) -> String {
    let err = rpc::params::<ReportParams>(report(extra)).unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    err.message
}

#[test]
fn rdt1_a_report_delivery_given_as_an_integer_is_recorded() {
    for delivery in [json!(77), json!("77")] {
        let got = rpc::params::<ReportParams>(report(json!({"delivery": delivery}))).unwrap();
        assert_eq!(got.delivery, "77");
    }
}

#[test]
fn rdt1_a_report_delivery_that_is_no_id_is_refused() {
    for delivery in [json!(1.5), json!(-1), json!(true), Value::Null] {
        let message = refused(json!({"delivery": delivery}));
        assert!(message.contains("delivery"), "{message}");
    }
}

#[test]
fn ay34_a_target_revision_given_as_an_integer_is_recorded() {
    for revision in [json!(1), json!("1")] {
        let got = rpc::params::<ReportParams>(report(
            json!({"delivery": 1, "target": {"id": "t", "revision": revision}}),
        ))
        .unwrap();
        assert_eq!(got.target.revision, "1");
    }
}

#[test]
fn ay34_a_target_revision_that_is_no_number_is_refused() {
    for revision in [json!(1.5), json!(-1), json!(true), Value::Null] {
        let message = refused(json!({"delivery": 1, "target": {"id": "t", "revision": revision}}));
        assert!(message.contains("revision"), "{message}");
    }
}

#[test]
fn rdt2_a_refused_confidence_names_its_object_shape() {
    for confidence in [json!("medium"), json!(3), json!(["medium"])] {
        assert_eq!(
            refused(json!({"delivery": 1, "confidence": confidence})),
            "invalid params: confidence must be an object {\"level\": \"medium\" or \"low\", \"reason\": text}"
        );
    }
    let message = refused(json!({"delivery": 1, "confidence": {"level": "low"}}));
    assert!(message.contains("reason"), "{message}");
}
