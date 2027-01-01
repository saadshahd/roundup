use super::ay19_tests::{idle_agy, note};
use super::*;

fn restore_status(rail: &crate::inbox::tests::BatchRail, kind: Kind, revision: &str) {
    let mut nodes = lock(&rail.nodes);
    let door = nodes[0].door_mut().unwrap();
    door.status = Some(contracts::Status {
        kind,
        label: "idle".into(),
        since: 100_000,
        finished: "1".into(),
        waiting: None,
    });
    door.status_revision = contracts::agent::Ordinal::parse(revision);
}

#[tokio::test(start_paused = true)]
async fn ay35_an_idle_agy_agent_restored_after_a_restart_takes_its_message() {
    let (messages, rail, typist, ctx) = idle_agy(contracts::agent::Channel::Up).await;
    lock(&rail.nodes)[0].door_mut().unwrap().status_revision = None;
    let sent = messages.send(&ctx, note("review this")).await.unwrap();
    assert_eq!(sent.status, MessageStatus::Pending);
    assert!(lock(&typist.typed).is_empty());

    restore_status(&rail, Kind::Idle, "2");
    crate::delivery::on_status(&messages.inner, "agy-1", "1", "2", Kind::Idle).await;
    assert_eq!(lock(&typist.typed).len(), 1);
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);

    let again = messages.send(&ctx, note("and this")).await.unwrap();
    assert_eq!(again.status, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn ay35_a_message_pending_over_a_minute_on_an_idle_receiver_names_it() {
    let (messages, _rail, typist, ctx) = idle_agy(contracts::agent::Channel::Up).await;
    typist.busy.store(true, std::sync::atomic::Ordering::SeqCst);
    let sent = messages.send(&ctx, note("review this")).await.unwrap();
    assert_eq!(sent.waiting.as_deref(), Some(failure::RECEIVER_BUSY));

    typist
        .now
        .store(170_000, std::sync::atomic::Ordering::SeqCst);
    failure::sweep(&messages.inner).await;
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    let shown = failure::with_waiting(&messages.inner, got).unwrap();
    assert_eq!(shown.waiting.as_deref(), Some(failure::IDLE_UNWRITTEN));

    typist
        .busy
        .store(false, std::sync::atomic::Ordering::SeqCst);
    typist
        .now
        .store(176_000, std::sync::atomic::Ordering::SeqCst);
    failure::sweep(&messages.inner).await;
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);
}

#[tokio::test(start_paused = true)]
async fn ay35_a_wake_on_a_receiver_with_an_unwritten_note_answers_not_fired_and_fires_on_delivery()
{
    let (messages, _rail, typist, ctx) = idle_agy(contracts::agent::Channel::Up).await;
    typist.busy.store(true, std::sync::atomic::Ordering::SeqCst);
    let sent = messages.send(&ctx, note("review this")).await.unwrap();
    assert!(
        messages
            .receivers_unwritten(&ctx.actor.id)
            .unwrap()
            .is_empty()
    );

    typist
        .now
        .store(170_000, std::sync::atomic::Ordering::SeqCst);
    let unwritten = messages.receivers_unwritten(&ctx.actor.id).unwrap();
    assert!(unwritten.contains("agy-1"), "{unwritten:?}");

    typist
        .busy
        .store(false, std::sync::atomic::Ordering::SeqCst);
    failure::sweep(&messages.inner).await;
    let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
    assert_eq!(got.status, MessageStatus::Delivered);
    assert!(
        messages
            .receivers_unwritten(&ctx.actor.id)
            .unwrap()
            .is_empty()
    );
}

#[tokio::test(start_paused = true)]
async fn ts24_a_message_pending_over_a_minute_on_an_idle_agent_names_it_for_every_engine() {
    for engine in ["claude-code", "codex", "opencode", "agy"] {
        let (messages, rail, typist, ctx) = idle_agy(contracts::agent::Channel::Up).await;
        lock(&rail.nodes)[0].door_mut().unwrap().engine = Some(engine.into());
        typist.busy.store(true, std::sync::atomic::Ordering::SeqCst);
        let sent = messages.send(&ctx, note("review this")).await.unwrap();
        assert_eq!(
            sent.waiting.as_deref(),
            Some(failure::RECEIVER_BUSY),
            "{engine}"
        );

        typist
            .now
            .store(170_000, std::sync::atomic::Ordering::SeqCst);
        failure::sweep(&messages.inner).await;
        let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
        let shown = failure::with_waiting(&messages.inner, got).unwrap();
        assert_eq!(
            shown.waiting.as_deref(),
            Some(failure::IDLE_UNWRITTEN),
            "{engine}"
        );

        typist
            .busy
            .store(false, std::sync::atomic::Ordering::SeqCst);
        typist
            .now
            .store(176_000, std::sync::atomic::Ordering::SeqCst);
        failure::sweep(&messages.inner).await;
        let got = lock(&messages.inner.store).get(sent.id).unwrap().unwrap();
        assert_eq!(got.status, MessageStatus::Delivered, "{engine}");
        assert_eq!(lock(&typist.typed).len(), 1, "{engine}");
    }
}

#[tokio::test(start_paused = true)]
async fn ts24_a_message_waiting_on_a_busy_receiver_names_the_status_that_holds_it() {
    for (kind, label, want) in [
        (
            Kind::Working,
            "",
            "the receiver is busy (working); written when it is idle",
        ),
        (
            Kind::Working,
            "starting",
            "the receiver is busy (starting); written when it is idle",
        ),
        (
            Kind::NeedsYou,
            "asks",
            "the receiver is busy (needs-you); written when it is idle",
        ),
        (
            Kind::Blocked,
            "blocked",
            "the receiver is busy (blocked); written when it is idle",
        ),
    ] {
        let (messages, rail, typist, ctx) = idle_agy(contracts::agent::Channel::Up).await;
        typist.busy.store(true, std::sync::atomic::Ordering::SeqCst);
        lock(&rail.nodes)[0].door_mut().unwrap().status = Some(contracts::Status {
            kind,
            label: label.into(),
            since: 100_000,
            finished: "1".into(),
            waiting: None,
        });
        let sent = messages.send(&ctx, note("review this")).await.unwrap();
        assert_eq!(sent.waiting.as_deref(), Some(want));
    }
}
