#![allow(clippy::unwrap_used)]
use contracts::message::ReportParams;
use serde_json::{Value, json};

fn report(key: &str, caveats: &[usize]) -> Value {
    json!({
        "id": "1", "key": key, "delivery": "d",
        "target": {"id": "t", "revision": "1"},
        "result": "done", "next": "", "state": "reported",
        "check": {"kind": "unsupported", "source": "none"},
        "caveats": caveats.iter().map(|n| "c".repeat(*n)).collect::<Vec<_>>(),
    })
}

#[test]
fn rcl1_a_caveat_of_1024_bytes_is_recorded_and_1025_is_refused() {
    let whole = rpc::params::<ReportParams>(report("k", &[1024])).unwrap();
    assert_eq!(whole.caveats[0].len(), 1024);
    let refused = rpc::params::<ReportParams>(report("k", &[1025])).unwrap_err();
    assert_eq!(
        refused.message,
        "invalid params: caveats[0] must be at most 1024 bytes"
    );
}

#[test]
fn rcl2_a_refused_report_field_names_its_path_and_bound() {
    let said = |params| rpc::params::<ReportParams>(params).unwrap_err().message;
    assert_eq!(
        said(report(&"k".repeat(257), &[])),
        "invalid params: key must be at most 256 bytes"
    );
    assert_eq!(
        said(report("k", &[10, 1025])),
        "invalid params: caveats[1] must be at most 1024 bytes"
    );
}
