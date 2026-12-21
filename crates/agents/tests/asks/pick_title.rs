use super::*;

#[tokio::test]
async fn a11497_a_seven_word_pick_title_is_cut_to_six_for_workstream_and_order_alike() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let ask = f.h.waiting("fix the bug").await;
    let mut events = f.h.ctx.bus.subscribe();
    f.h.asks
        .call(
            &f.h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"new","title":"one two three four five six seven"}}),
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
