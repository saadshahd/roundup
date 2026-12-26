use super::*;

#[tokio::test]
async fn p9640c_pad_text_round_trips_the_delimiter_row() {
    let rig = Rig::new();
    let a = agent("a");
    let text = "| a | b | c |\n|---|----------|-----|\n| 1 | 2 | 3 |\n";
    rig.ok(&a, "pad.create", json!({"name": "notes", "text": text}))
        .await;

    let read = rig.ok(&a, "pad.read", json!({"name": "notes"})).await;
    assert_eq!(read["text"], text);
    rig.ok(
        &a,
        "pad.write",
        json!({"name": "notes", "text": read["text"]}),
    )
    .await;
    let again = rig.ok(&a, "pad.read", json!({"name": "notes"})).await;
    assert_eq!(again["text"], text);
}
