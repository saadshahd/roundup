use super::*;

async fn listed_with_text_of(len: usize) -> String {
    let rig = Rig::new();
    rig.create("big", &"x".repeat(len)).await;
    let list = rig.ok(&agent("a"), "pad.list", json!(null)).await;
    let row = &list[0];
    assert!(row.get("text").is_none() && row.get("body").is_none());
    for field in [
        "name",
        "incarnation",
        "revision",
        "home",
        "visibility",
        "creator",
        "updated_at",
    ] {
        assert!(row.get(field).is_some(), "{field}");
    }
    list.to_string()
}

#[tokio::test]
async fn re8934b_a_pad_list_payload_is_the_same_size_for_1_kb_and_1_mb() {
    let small = listed_with_text_of(1024).await;
    let large = listed_with_text_of(1024 * 1024).await;
    assert!(
        small.len().abs_diff(large.len()) * 100 <= small.len(),
        "{} vs {}",
        small.len(),
        large.len()
    );
}

#[tokio::test]
async fn re8934a_pad_get_returns_one_row_and_logs_no_touch() {
    let rig = Rig::new();
    rig.create("notes", "some text").await;
    rig.create("other", "more").await;
    let touches = rig.touches.history("pad:notes").unwrap().len();

    let row = rig
        .ok(&agent("a"), "pad.get", json!({"name": "notes"}))
        .await;

    let listed = rig.ok(&agent("a"), "pad.list", json!(null)).await;
    let from_list = listed
        .as_array()
        .unwrap()
        .iter()
        .find(|r| r["name"] == "notes")
        .unwrap();
    assert_eq!(&row, from_list);
    assert_eq!(rig.touches.history("pad:notes").unwrap().len(), touches);

    let missing = rig
        .fail(&agent("a"), "pad.get", json!({"name": "nope"}))
        .await;
    assert_eq!(missing.code, code::NOT_FOUND);
}
