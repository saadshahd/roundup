use super::*;

#[tokio::test]
async fn a35_a_previously_stopped_door_restarts_with_its_retained_messages() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let gone = h
        .send(Actor::user(), "door", "retained across the stop")
        .await;
    h.status("1", "2", Kind::Done).await;
    h.rail.0.lock().unwrap()[0]
        .door_mut()
        .unwrap()
        .status
        .as_mut()
        .unwrap()
        .kind = Kind::Done;
    h.rail.0.lock().unwrap()[0]
        .door_mut()
        .unwrap()
        .status_revision = Some(contracts::agent::Ordinal::parse("2").unwrap());
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    h.next();
    h.messages.release_restart("door", "c", "2").await.unwrap();
    let thread = h.messages.thread("door").unwrap();
    assert_eq!(
        thread
            .iter()
            .map(|m| (m.id, m.status, m.reason))
            .collect::<Vec<_>>(),
        vec![(gone.id, MessageStatus::Delivered, None)]
    );
    assert_eq!(h.inbox.written().len(), 1);
}

#[tokio::test]
async fn a35_retirement_preserves_records_after_removal_and_old_events() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Idle);
    let delivered = h.send(Actor::user(), "door", "delivered").await;
    assert_eq!(
        h.messages.thread("door").unwrap()[0].status,
        MessageStatus::Delivered
    );
    assert_eq!(h.messages.thread("door").unwrap()[0].id, delivered.id);
    h.rail.0.lock().unwrap()[0] = edit(agent_node("door", Kind::Working), |door| {
        door.status_revision = contracts::agent::Ordinal::parse("2");
    });
    let written = h.inbox.written();
    h.send(Actor::user(), "door", "pending").await;
    h.send(agent("a"), "door", "second").await;
    h.call(
        "route.set",
        json!({"from":"a","to":"door","delivery":"drop"}),
    )
    .await;
    h.send(agent("a"), "door", "final").await;
    let before = h.messages.thread("door").unwrap();
    h.messages.reserve_retirement("door", "c").await.unwrap();
    h.status("1", "2", Kind::Done).await;
    h.rail.0.lock().unwrap().retain(|n| n.id != "door");
    h.ctx.bus.emit(Actor::daemon(), EventData::RailChanged);
    h.status("1", "99", Kind::Idle).await;
    h.messages.complete_retirement("door", "c").await.unwrap();
    h.messages.complete_retirement("door", "c").await.unwrap();
    h.messages.reserve_retirement("door", "c").await.unwrap();
    assert!(
        h.messages
            .call(
                &h.ctx,
                "message.send",
                json!({"to":"door","kind":"note","body":"new"})
            )
            .await
            .is_err()
    );
    assert_eq!(h.messages.thread("door").unwrap(), before);
    assert_eq!(h.inbox.written(), written);
}

#[tokio::test]
async fn a35_retirement_failure_retries_keep_protection_and_completed_work() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.send(Actor::user(), "door", "first").await;
    h.send(Actor::user(), "skipped", "second").await;
    let before = h.messages.thread("door").unwrap();
    *h.fail.lock().unwrap() = Some("reserve_retirement".into());
    assert!(h.messages.reserve_retirement("door", "c").await.is_err());
    h.messages.reserve_retirement("door", "c").await.unwrap();
    assert!(h.messages.complete_retirement("door", "c").await.is_err());
    assert!(
        h.messages
            .reserve_retirement("door", "other")
            .await
            .is_err()
    );
    assert!(
        h.messages
            .reserve_restart("door", "restart", None)
            .await
            .is_err()
    );
    h.status("1", "2", Kind::Done).await;
    assert_eq!(h.messages.thread("door").unwrap(), before);
    h.rail.0.lock().unwrap().retain(|n| n.id != "door");
    *h.fail.lock().unwrap() = Some("complete_retirement".into());
    assert!(h.messages.complete_retirement("door", "c").await.is_err());
    h.status("1", "3", Kind::Error).await;
    assert_eq!(h.messages.thread("door").unwrap(), before);
    h.messages.complete_retirement("door", "c").await.unwrap();
    *h.fail.lock().unwrap() = Some("reserve_retirement".into());
    assert!(h.messages.reserve_retirement("skipped", "c").await.is_err());
    h.messages.complete_retirement("door", "c").await.unwrap();
    assert!(
        h.messages
            .complete_retirement("door", "other")
            .await
            .is_err()
    );
    assert!(
        h.messages
            .complete_retirement("unknown", "c")
            .await
            .is_err()
    );
    assert_eq!(h.messages.thread("door").unwrap(), before);
    assert!(h.inbox.written().is_empty());
}

#[test]
fn a35_retirement_reopen_before_after_removal_and_completion_never_delivers() {
    for stage in 0..3 {
        let dir = tempfile::tempdir().unwrap();
        let h = RestartHarness::new(dir.path());
        let first = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        first.block_on(async {
            h.send(Actor::user(), "door", "pending").await;
            h.send(agent("a"), "door", "second").await;
            h.call(
                "route.set",
                json!({"from":"b","to":"door","delivery":"drop"}),
            )
            .await;
            h.send(agent("b"), "door", "final").await;
            h.messages.reserve_retirement("door", "c").await.unwrap();
            if stage > 0 {
                h.rail.0.lock().unwrap().retain(|n| n.id != "door");
            }
            if stage == 2 {
                h.messages.complete_retirement("door", "c").await.unwrap();
            }
        });
        drop(first);
        let before = h.messages.thread("door").unwrap();
        drop(h);
        let recovered = RestartHarness::new(dir.path());
        if stage > 0 {
            recovered.rail.0.lock().unwrap().retain(|n| n.id != "door");
        }
        let second = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .start_paused(true)
            .build()
            .unwrap();
        second.block_on(async {
            recovered
                .messages
                .reserve_retirement("door", "c")
                .await
                .unwrap();
            if stage == 0 {
                recovered.next();
                assert!(
                    recovered
                        .messages
                        .call(
                            &recovered.ctx,
                            "message.send",
                            json!({"to":"door","kind":"note","body":"new"})
                        )
                        .await
                        .is_err()
                );
            }
            recovered.status("2", "3", Kind::Idle).await;
            recovered.rail.0.lock().unwrap().retain(|n| n.id != "door");
            for _ in 0..=recovered.ctx.bus.capacity() {
                recovered
                    .ctx
                    .bus
                    .emit(Actor::daemon(), EventData::TerminalChanged);
            }
            recovered.status("1", "99", Kind::Done).await;
            recovered
                .messages
                .complete_retirement("door", "c")
                .await
                .unwrap();
            recovered
                .messages
                .complete_retirement("door", "c")
                .await
                .unwrap();
            assert_eq!(recovered.messages.thread("door").unwrap(), before);
            assert!(recovered.inbox.written().is_empty());
        });
    }
}

#[tokio::test]
async fn a35_retirement_keeps_a_delivered_question_on_receiver_loss() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Idle);
    let ctx = Ctx {
        actor: agent("a"),
        bus: h.ctx.bus.clone(),
        touches: h.ctx.touches.clone(),
    };
    h.messages
        .call(
            &ctx,
            "message.send",
            json!({"to":"door","kind":"question","body":"which?"}),
        )
        .await
        .unwrap();
    let before = h.messages.thread("door").unwrap();
    assert_eq!(before[0].status, MessageStatus::Delivered);
    let written = h.inbox.written();
    h.messages.reserve_retirement("door", "c").await.unwrap();
    h.rail.0.lock().unwrap().retain(|n| n.id != "door");
    h.send(Actor::daemon(), "skipped", "settle").await;
    h.ctx.bus.emit(Actor::daemon(), EventData::RailChanged);
    h.status("1", "2", Kind::Done).await;
    h.messages.complete_retirement("door", "c").await.unwrap();
    h.send(Actor::daemon(), "skipped", "settle again").await;
    assert_eq!(h.messages.thread("door").unwrap(), before);
    assert!(h.messages.thread("you").unwrap().is_empty());
    assert_eq!(h.inbox.written(), written);
}

#[tokio::test]
async fn a35_a_stopped_later_agent_retires_without_reviving_final_messages() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let pending = h.send(Actor::user(), "door", "ordinary stop").await;
    h.status("1", "2", Kind::Done).await;
    h.rail.0.lock().unwrap()[0] = edit(workstream(agent_node("door", Kind::Done)), |door| {
        door.status = Some(Status {
            kind: Kind::Done,
            label: "stopped".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        });
        door.status_revision = None;
        door.terminal_id = None;
    });
    let before = h.messages.thread("door").unwrap();
    assert_eq!(
        (before[0].id, before[0].status, before[0].reason),
        (pending.id, MessageStatus::Pending, None)
    );
    h.messages.reserve_retirement("door", "c").await.unwrap();
    h.rail.0.lock().unwrap().retain(|n| n.id != "door");
    h.ctx.bus.emit(Actor::daemon(), EventData::RailChanged);
    h.status("1", "3", Kind::Idle).await;
    h.messages.complete_retirement("door", "c").await.unwrap();
    assert_eq!(h.messages.thread("door").unwrap(), before);
    assert!(h.inbox.written().is_empty());
}

#[tokio::test]
async fn u7191d_the_retirement_hold_frees_after_a_failure() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.send(Actor::user(), "door", "first").await;
    h.messages.reserve_retirement("door", "c").await.unwrap();
    h.status("1", "2", Kind::Done).await;
    h.rail.0.lock().unwrap()[0] = edit(agent_node("door", Kind::Done), |door| {
        door.status_revision = contracts::agent::Ordinal::parse("2");
    });
    let refused = h
        .messages
        .reserve_restart("door", "r", None)
        .await
        .unwrap_err();
    assert!(
        refused.to_string().contains("another restart reserved"),
        "{refused}"
    );
    h.messages.take_over_restart("door", "r").await.unwrap();
    h.messages.reserve_restart("door", "r", None).await.unwrap();
}
