#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]
use contracts::agent::Instructions;
use rpc::code;
use serde_json::json;

fn history(order_current: Option<&str>) -> Instructions {
    let rev = |r: &str, agent: &str, instruction: serde_json::Value| {
        let mut v = json!({"revision":r,"agent":agent,"workstream":null});
        v.as_object_mut()
            .unwrap()
            .extend(instruction.as_object().unwrap().clone());
        v
    };
    let delivery = |id: &str, revision: &str, attempt: &str, state: &str| json!({"id":id,"revision":revision,"attempt":attempt,"text":"t","state":state});
    serde_json::from_value(json!({
        "project":"p","home":null,"current":order_current,
        "revisions":[
            rev("1","7",json!({"kind":"order","order":{"kind":"work","ask":"Do it.","limits":[]}})),
            rev("2","7",json!({"kind":"message","message":9,"text":"handed off"})),
            rev("3","8",json!({"kind":"order","order":{"kind":"work","ask":"Other.","limits":[]}})),
        ],
        "deliveries":[
            delivery("10","1","1","submitted"),
            delivery("11","2","2","submitted"),
            delivery("12","2","3","prepared"),
            delivery("13","3","1","submitted"),
        ],
    }))
    .unwrap()
}

fn said(h: &Instructions, attempt: Option<&str>, named: &str) -> String {
    let err = rupd::test_support::report_delivery(h, attempt, named).unwrap_err();
    assert_eq!(err.code, code::CONFLICT);
    err.message
}

#[test]
fn rn10730a_a_report_naming_the_spawn_prompt_is_accepted_after_a_new_attempt() {
    let h = history(Some("1"));
    let got = rupd::test_support::report_delivery(&h, Some("3"), "10").unwrap();
    assert_eq!((got.id.as_str(), got.revision.as_str()), ("10", "1"));
}

#[test]
fn rn10730a_a_report_naming_a_handed_off_instruction_is_accepted() {
    let h = history(Some("1"));
    let got = rupd::test_support::report_delivery(&h, Some("3"), "11").unwrap();
    assert_eq!((got.id.as_str(), got.revision.as_str()), ("11", "2"));
}

#[test]
fn rn10730a_an_unsubmitted_or_foreign_delivery_is_still_refused() {
    let h = history(Some("1"));
    said(&h, Some("3"), "12");
    said(&h, Some("3"), "13");
    said(&h, Some("3"), "999");
    said(&history(None), Some("3"), "10");
}

#[test]
fn rn10730b_a_refused_report_names_the_expected_delivery() {
    let h = history(Some("1"));
    assert!(said(&h, Some("3"), "12").contains("expected delivery 11"));
    assert!(said(&history(None), Some("3"), "10").contains("no open Work order"));
}
