use contracts::agent::{ASK_CAP, Order};

#[test]
fn o18_the_schema_names_the_ask_and_title_caps() {
    let schema = serde_json::to_value(schemars::schema_for!(Order)).unwrap();
    let work = &schema["oneOf"][0]["properties"];
    assert_eq!(work["ask"]["maxLength"], ASK_CAP);
    assert!(work["ask"]["description"].as_str().unwrap().contains("200"));
    assert!(
        work["title"]["description"]
            .as_str()
            .unwrap()
            .contains("six words")
    );
    assert!(work["done"].get("maxLength").is_none());
    assert!(work["limits"].get("maxItems").is_none());
}
