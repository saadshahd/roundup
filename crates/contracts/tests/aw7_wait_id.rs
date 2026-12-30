#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use contracts::agent::WaitEndParams;
use serde_json::json;

#[test]
fn aw7_a_wait_id_sent_as_a_whole_number_ends_the_wait() {
    let number: WaitEndParams = serde_json::from_value(json!({"wait": 453, "id": "307"})).unwrap();
    let string: WaitEndParams =
        serde_json::from_value(json!({"wait": "453", "id": "307"})).unwrap();
    assert_eq!(number.wait, "453");
    assert_eq!(number.wait, string.wait);
    assert_eq!(number.id, "307");
}

#[test]
fn aw7_a_wait_id_that_is_not_a_whole_number_is_refused_naming_the_value() {
    for (sent, shown) in [
        (json!(1.5), "1.5"),
        (json!(-3), "-3"),
        (json!(""), "\"\""),
        (json!("x"), "\"x\""),
    ] {
        let err = serde_json::from_value::<WaitEndParams>(json!({"wait": sent, "id": "307"}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("wait must be") && err.contains(shown), "{err}");
    }
}
