#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use contracts::agent::WakeParams;

#[test]
fn b56a_the_contract_is_regenerated() {
    let generated = include_str!("../../../packages/contracts/generated/agent/WakeParams.ts");
    assert!(generated.contains("within?: number"), "{generated}");
    let with_deadline: WakeParams =
        serde_json::from_value(serde_json::json!({"ids": ["1"], "within": 5})).unwrap();
    assert_eq!(with_deadline.within, Some(5));
    let omitted: WakeParams = serde_json::from_value(serde_json::json!({"ids": ["1"]})).unwrap();
    assert_eq!(omitted.within, None);
}
