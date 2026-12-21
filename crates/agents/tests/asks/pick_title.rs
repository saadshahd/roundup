use super::*;

#[tokio::test]
async fn a11497_a_pick_title_over_six_words_is_invalid_params_and_changes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let ask = f.h.waiting("fix the bug").await;
    let err = f
        .h
        .asks
        .call(
            &f.h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"new","title":"one two three four five six seven"}}),
        )
        .await
        .unwrap_err();
    assert_eq!(err.code, code::INVALID_PARAMS);
    assert!(
        err.message.contains("order title is 7 words, max 6"),
        "{}",
        err.message
    );
    let after =
        f.h.asks
            .call(&f.h.ctx, "ask.list", Value::Null)
            .await
            .unwrap();
    assert_eq!(after[0]["parts"][0]["state"], "waiting");
    let tree =
        f.h.agents
            .call(&f.h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap();
    assert_eq!(tree.as_array().unwrap().len(), 0);
    f.stop().await;
}

#[tokio::test]
async fn a11497_a_six_word_pick_title_names_workstream_and_order_alike() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let ask = f.h.waiting("fix the bug").await;
    let mut events = f.h.ctx.bus.subscribe();
    f.h.asks
        .call(
            &f.h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"new","title":"one two three four five six"}}),
        )
        .await
        .unwrap();
    loop {
        let event = tokio::time::timeout(Duration::from_secs(5), events.recv())
            .await
            .unwrap()
            .unwrap();
        if matches!(event.data, contracts::EventData::RailChanged) {
            break;
        }
    }
    let tree =
        f.h.agents
            .call(&f.h.ctx, "rail.tree", Value::Null)
            .await
            .unwrap();
    assert_eq!(tree[0]["name"], "one two three four five six");
    assert_eq!(tree[0]["work"]["title"], tree[0]["name"]);
    f.stop().await;
}
