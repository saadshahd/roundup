use contracts::agent::{Extras, ExtrasAddParams};
use serde_json::json;

const SHAPE: &str = "extras takes an object such as {\"mcp\":[\"atlassian\"]}, with skills, plugins and mcp each a list of names, not";

#[test]
fn lc35_a_string_or_list_for_extras_names_the_object_shape() {
    for (value, found) in [
        (json!("[\"hope\"]"), "a string"),
        (json!(["hope"]), "a list"),
    ] {
        let err = serde_json::from_value::<ExtrasAddParams>(json!({"id": "1", "extras": value}))
            .unwrap_err()
            .to_string();
        assert!(err.contains(&format!("{SHAPE} {found}")), "{err}");
    }
}

#[test]
fn lc35_an_object_still_parses() {
    let extras: Extras = serde_json::from_value(json!({"mcp": ["atlassian"]})).unwrap();
    assert_eq!(
        extras,
        Extras {
            mcp: vec!["atlassian".into()],
            ..Extras::default()
        }
    );
}
