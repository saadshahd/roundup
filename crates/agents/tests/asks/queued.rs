use super::*;

#[tokio::test]
async fn a41_a_queued_part_never_waits_for_ever() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    f.changed(&mut events, &ask["id"], "queued").await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(301)).await;
    f.changed_within(&mut events, &ask["id"], "failed", None)
        .await;
    let reason = f.h.list().await[0]["parts"][0]["reason"].to_string();
    assert!(reason.contains("did not take this in 5 minutes"));
    assert!(f.bytes.try_recv().is_err());
    tokio::time::resume();
    f.stop().await;
}

#[tokio::test]
async fn a41_a_blocked_door_still_takes_the_part_at_idle_inside_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    f.changed(&mut events, &ask["id"], "queued").await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(240)).await;
    assert_eq!(f.h.list().await[0]["parts"][0]["state"], "queued");
    tokio::time::resume();
    f.signal(&id, "Stop").await;
    assert_eq!(f.read().await, paste("later"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    assert!(f.bytes.try_recv().is_err());
    f.stop().await;
}

#[tokio::test]
async fn a41_a_typed_part_stays_typed_past_the_bound() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work hello").await;
    assert_eq!(f.read().await, paste("hello"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(301)).await;
    tokio::task::yield_now().await;
    assert_eq!(f.h.list().await[0]["parts"][0]["state"], "typed");
    tokio::time::resume();
    f.stop().await;
}

#[tokio::test]
async fn a42_a_failed_queued_part_can_be_retried() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    f.changed(&mut events, &ask["id"], "queued").await;
    tokio::time::pause();
    tokio::time::advance(Duration::from_secs(301)).await;
    f.changed_within(&mut events, &ask["id"], "failed", None)
        .await;
    assert!(f.bytes.try_recv().is_err());
    tokio::time::resume();
    f.h.asks
        .call(
            &f.h.ctx,
            "ask.pick",
            json!({"id":ask["id"],"part":0,"target":{"kind":"workstream","id":id}}),
        )
        .await
        .unwrap();
    f.changed(&mut events, &ask["id"], "queued").await;
    f.signal(&id, "Stop").await;
    assert_eq!(f.read().await, paste("later"));
    f.signal(&id, "UserPromptSubmit").await;
    f.changed(&mut events, &ask["id"], "typed").await;
    assert!(f.bytes.try_recv().is_err());
    f.stop().await;
}

#[tokio::test]
async fn a42_dropping_a_queued_part_types_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let mut f = DoorHarness::open(dir.path());
    let id = f.workstream().await;
    f.start(&id).await;
    f.signal(&id, "UserPromptSubmit").await;
    let mut events = f.h.ctx.bus.subscribe();
    let ask = f.h.send("@Work later").await;
    f.changed(&mut events, &ask["id"], "queued").await;
    let dropped =
        f.h.asks
            .call(
                &f.h.ctx,
                "ask.pick",
                json!({"id":ask["id"],"part":0,"target":{"kind":"drop"}}),
            )
            .await
            .unwrap();
    assert_eq!(dropped["parts"][0]["state"], "dropped");
    f.signal(&id, "Stop").await;
    tokio::time::sleep(Duration::from_millis(200)).await;
    assert!(f.bytes.try_recv().is_err());
    f.stop().await;
}
