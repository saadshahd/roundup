use contracts::agent::Order;

#[test]
fn o22_the_schema_has_no_ask_maxlength_and_says_it_is_shown_cut() {
    let schema = serde_json::to_value(schemars::schema_for!(Order)).unwrap();
    let work = &schema["oneOf"][0]["properties"];
    assert!(work["ask"].get("maxLength").is_none());
    assert!(
        work["ask"]["description"]
            .as_str()
            .unwrap()
            .contains("shown cut")
    );
    assert!(
        work["title"]["description"]
            .as_str()
            .unwrap()
            .contains("six words")
    );
    assert!(work["done"].get("maxLength").is_none());
    assert!(work["limits"].get("maxItems").is_none());
}
