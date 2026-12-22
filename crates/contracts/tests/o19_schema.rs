#![allow(clippy::unwrap_used, clippy::indexing_slicing)]

use contracts::agent::CreateWorkstreamParams;
use contracts::agent::{ASK_CAP, HandoffParams, LaunchParams, SetOrderParams, TITLE_CAP};

fn description<T: schemars::JsonSchema>() -> String {
    let schema = serde_json::to_value(schemars::schema_for!(T)).unwrap();
    schema["properties"]["order"]["description"]
        .as_str()
        .unwrap()
        .to_owned()
}

#[test]
fn o19_the_order_property_names_both_caps() {
    let descriptions = [
        description::<LaunchParams>(),
        description::<CreateWorkstreamParams>(),
        description::<SetOrderParams>(),
        description::<HandoffParams>(),
    ];
    for text in descriptions {
        assert!(text.contains(&format!("{ASK_CAP} characters")), "{text}");
        assert!(text.contains(&format!("{TITLE_CAP} words")), "{text}");
    }
}

#[test]
fn o22_the_order_property_says_a_long_ask_is_shown_cut() {
    for text in [
        description::<LaunchParams>(),
        description::<CreateWorkstreamParams>(),
        description::<SetOrderParams>(),
        description::<HandoffParams>(),
    ] {
        assert!(text.contains("shown cut"), "{text}");
        assert!(!text.contains("refused"), "{text}");
    }
}

#[test]
fn o20_the_schema_says_a_long_title_is_cut() {
    let descriptions = [
        description::<LaunchParams>(),
        description::<CreateWorkstreamParams>(),
        description::<SetOrderParams>(),
        description::<HandoffParams>(),
    ];
    for text in descriptions {
        assert!(
            text.contains(&format!("cut to its first {TITLE_CAP} words")),
            "{text}"
        );
    }
}
