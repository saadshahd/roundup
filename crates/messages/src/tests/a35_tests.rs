use super::*;
use super::{FakeInbox, GatedInbox, attach_inbox, fake_inbox};

fn texts(inbox: &FakeInbox) -> Vec<String> {
    inbox.typed().into_iter().map(|t| t.1).collect()
}

#[tokio::test]
async fn a35_reserved_messages_wait_for_the_next_attempt_release() {
    let dir = tempfile::tempdir().unwrap();
    let rail = FakeRail::new(vec![workstream(agent_node("door", Kind::Working))]);
    let bus = Bus::new();
    let m = Messages::open(dir.path(), bus.clone(), rail.clone()).unwrap();
    let inbox = attach_inbox(&m, true);
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    m.call(
        &ctx,
        "message.send",
        json!({"to":"door","kind":"note","body":"queued"}),
    )
    .await
    .unwrap();
    m.reserve_restart("door", "rewind-c", None).await.unwrap();
    *rail.0.lock().unwrap() = vec![agent_node("door", Kind::Done)];
    assert!(m.release_restart("door", "rewind-c", "2").await.is_err());
    let next = at(agent_node("door", Kind::Idle), "2", "2");
    *rail.0.lock().unwrap() = vec![next];
    m.reserve_restart("door", "rewind-c", None).await.unwrap();
    assert!(inbox.written().is_empty());
    m.release_restart("door", "rewind-c", "2").await.unwrap();
    m.release_restart("door", "rewind-c", "2").await.unwrap();
    assert_eq!(texts(&inbox), ["queued"]);
    assert_eq!(
        m.thread("door").unwrap()[0].status,
        MessageStatus::Delivered
    );
}

struct RestartHarness {
    messages: Messages,
    rail: Arc<FakeRail>,
    ctx: Ctx,
    inbox: Arc<FakeInbox>,
    fail: Arc<StdMutex<Option<String>>>,
}

impl RestartHarness {
    fn new(dir: &Path) -> Self {
        let rail = FakeRail::new(vec![
            workstream(agent_node("door", Kind::Working)),
            agent_node("skipped", Kind::Working),
        ]);
        let bus = Bus::new();
        let fail: Arc<StdMutex<Option<String>>> = Arc::default();
        let failing = fail.clone();
        let touches = Arc::new(Touches::open(dir).unwrap());
        let clock = Arc::new(std::sync::atomic::AtomicI64::new(42));
        let reads = clock.clone();
        let env = Env {
            touches: touches.clone(),
            clock: Arc::new(move || reads.load(std::sync::atomic::Ordering::SeqCst)),
            fault: Arc::new(move |op| {
                let mut fail = failing.lock().unwrap();
                if fail.as_deref() == Some(op) {
                    *fail = None;
                    Err(crate::Error::internal("recording failed"))
                } else {
                    Ok(())
                }
            }),
        };
        let messages = Messages::open_with(dir, bus.clone(), rail.clone(), env).unwrap();
        messages.listen();
        let inbox = attach_inbox(&messages, true);
        Self {
            messages,
            rail,
            ctx: Ctx {
                actor: Actor::user(),
                bus,
                touches,
            },
            inbox,
            fail,
        }
    }

    async fn send(&self, from: Actor, to: &str, text: &str) -> Message {
        let ctx = Ctx {
            actor: from,
            bus: self.ctx.bus.clone(),
            touches: self.ctx.touches.clone(),
        };
        serde_json::from_value(
            self.messages
                .call(
                    &ctx,
                    "message.send",
                    json!({"to":to,"kind":"note","body":text}),
                )
                .await
                .unwrap(),
        )
        .unwrap()
    }

    async fn call(&self, method: &str, p: Value) {
        self.messages.call(&self.ctx, method, p).await.unwrap();
    }

    fn next(&self) {
        self.rail.0.lock().unwrap()[0] = at(agent_node("door", Kind::Idle), "2", "2");
    }

    async fn status(&self, attempt: &str, revision: &str, kind: Kind) {
        start_listener(&self.messages.inner);
        let mut completed = self.messages.inner.completed.subscribe();
        self.ctx.bus.emit(
            Actor::daemon(),
            EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
                end: None,
                ended: false,
                id: "door".into(),
                attempt: contracts::agent::Ordinal::parse(attempt).unwrap(),
                status_revision: contracts::agent::Ordinal::parse(revision).unwrap(),
                status: Status {
                    kind,
                    label: "test".into(),
                    since: 0,
                    finished: "0".into(),
                    waiting: None,
                },
            })),
        );
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            while completed.recv().await.unwrap() != "on_status" {}
        })
        .await
        .expect("status reconciliation completed");
    }
}

#[tokio::test]
async fn a35_restart_keeps_b7_order() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let first = h.send(Actor::user(), "door", "first").await;
    let second = h.send(agent("a"), "door", "second").await;
    let third = h.send(agent("b"), "door", "third").await;
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    h.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Error);
    h.status("1", "3", Kind::Error).await;
    h.next();
    h.status("2", "2", Kind::Idle).await;
    h.status("1", "99", Kind::Done).await;
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    let before = h.messages.thread("door").unwrap();
    assert_eq!(
        before
            .iter()
            .map(|m| (m.id, m.status, m.reason))
            .collect::<Vec<_>>(),
        vec![
            (first.id, MessageStatus::Pending, None),
            (second.id, MessageStatus::Pending, None),
            (third.id, MessageStatus::Pending, None)
        ]
    );
    assert!(h.inbox.written().is_empty());
    h.messages.release_restart("door", "c", "2").await.unwrap();
    assert_eq!(h.inbox.written(), [first.id, second.id, third.id]);
}

#[tokio::test]
async fn a35_a_skipped_agents_pending_message_is_untouched() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let waiting = h.send(agent("a"), "skipped", "wait").await;
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    h.next();
    h.messages.release_restart("door", "c", "2").await.unwrap();
    let saved = h.messages.thread("skipped").unwrap();
    assert_eq!(
        (saved[0].id, saved[0].status),
        (waiting.id, MessageStatus::Pending)
    );
    assert!(h.inbox.written().is_empty());
}

#[tokio::test]
async fn a35_first_prompt_recording_retries_without_a_second_note_or_steer() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.send(Actor::user(), "door", "earlier").await;
    let earlier = h.messages.thread("door").unwrap();
    h.messages
        .reserve_restart("door", "c", Some("rewound c"))
        .await
        .unwrap();
    h.next();
    assert!(h.messages.release_restart("door", "c", "2").await.is_err());
    *h.fail.lock().unwrap() = Some("record_restart_prompt".into());
    assert!(
        h.messages
            .record_restart_prompt("door", "c", "2")
            .await
            .is_err()
    );
    assert_eq!(h.messages.thread("door").unwrap(), earlier);
    *h.fail.lock().unwrap() = Some("publish_restart_prompt".into());
    assert!(
        h.messages
            .record_restart_prompt("door", "c", "2")
            .await
            .is_err()
    );
    let note = h
        .messages
        .record_restart_prompt("door", "c", "2")
        .await
        .unwrap();
    assert_eq!(
        h.messages
            .record_restart_prompt("door", "c", "2")
            .await
            .unwrap(),
        note
    );
    let thread = h.messages.thread("door").unwrap();
    assert_eq!(&thread[..earlier.len()], &earlier);
    assert_eq!(note.from, Actor::user());
    assert_eq!(note.kind, MessageKind::Note);
    assert_eq!(note.status, MessageStatus::Delivered);
    assert_eq!(note.body, "rewound c");
    assert_eq!(h.ctx.touches.history(&item(note.id)).unwrap().len(), 1);
    assert!(h.inbox.written().is_empty());
}

#[tokio::test(start_paused = true)]
async fn a35_lag_resync_preserves_reserved_messages() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.send(Actor::user(), "door", "queued").await;
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    h.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Done);
    for _ in 0..=h.ctx.bus.capacity() {
        h.ctx.bus.emit(Actor::daemon(), EventData::TerminalChanged);
    }
    h.status("1", "2", Kind::Error).await;
    assert_eq!(
        h.messages.thread("door").unwrap()[0].status,
        MessageStatus::Pending
    );
    assert!(h.inbox.written().is_empty());
    h.next();
    h.messages.release_restart("door", "c", "2").await.unwrap();
    h.status("1", "99", Kind::Done).await;
    assert_eq!(texts(&h.inbox), ["queued"]);
    assert_eq!(
        h.messages.thread("door").unwrap()[0].status,
        MessageStatus::Delivered
    );
}

#[test]
fn a35_daemon_death_replays_queued_messages_and_the_acknowledged_note() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let first = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    first.block_on(async {
        h.send(Actor::user(), "door", "queue").await;
        h.send(agent("a"), "door", "ask").await;
        h.messages
            .reserve_restart("door", "c", Some("rewound"))
            .await
            .unwrap();
        h.next();
        *h.fail.lock().unwrap() = Some("publish_restart_prompt".into());
        assert!(
            h.messages
                .record_restart_prompt("door", "c", "2")
                .await
                .is_err()
        );
    });
    drop(first);
    let before = h.messages.thread("door").unwrap();
    let touches = h.ctx.touches.clone();
    drop(h);
    let recovered = RestartHarness::new(dir.path());
    let second = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap();
    second.block_on(async {
        recovered.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Done);
        recovered
            .messages
            .reserve_restart("door", "c", Some("rewound"))
            .await
            .unwrap();
        assert_eq!(recovered.messages.thread("door").unwrap(), before);
        let note = recovered
            .messages
            .record_restart_prompt("door", "c", "2")
            .await
            .unwrap();
        assert_eq!(note.id, before.last().unwrap().id);
        assert_eq!(touches.history(&item(note.id)).unwrap().len(), 1);
        recovered.next();
        recovered.rail.0.lock().unwrap()[0]
            .door_mut()
            .unwrap()
            .attempt = Some(contracts::agent::Ordinal::parse("3").unwrap());
        recovered
            .messages
            .release_restart("door", "c", "3")
            .await
            .unwrap();
        let after = recovered.messages.thread("door").unwrap();
        assert_eq!(
            after
                .iter()
                .map(|m| (m.status, m.reason))
                .collect::<Vec<_>>(),
            vec![
                (MessageStatus::Delivered, None),
                (MessageStatus::Delivered, None),
                (MessageStatus::Delivered, None)
            ]
        );
        assert_eq!(texts(&recovered.inbox), ["queue", "ask"]);
        recovered
            .messages
            .release_restart("door", "c", "3")
            .await
            .unwrap();
        assert_eq!(recovered.inbox.written().len(), 2);
    });
}

#[tokio::test]
async fn a35_failure_retains_the_same_retry_and_rejects_another_key() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.send(Actor::user(), "door", "queued").await;
    h.messages
        .reserve_restart("door", "c", Some("rewound"))
        .await
        .unwrap();
    assert!(
        h.messages
            .reserve_restart("door", "other", None)
            .await
            .is_err()
    );
    assert!(
        h.messages
            .reserve_restart("door", "c", Some("different"))
            .await
            .is_err()
    );
    h.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Error);
    h.status("1", "2", Kind::Error).await;
    assert!(h.messages.release_restart("door", "c", "2").await.is_err());
    h.next();
    h.messages
        .reserve_restart("door", "c", Some("rewound"))
        .await
        .unwrap();
    h.messages
        .record_restart_prompt("door", "c", "2")
        .await
        .unwrap();
    h.messages.release_restart("door", "c", "2").await.unwrap();
    assert_eq!(texts(&h.inbox), ["queued"]);
    h.rail.0.lock().unwrap()[0] = agent_node("door", Kind::Done);
    h.messages.release_restart("door", "c", "2").await.unwrap();
    h.messages
        .record_restart_prompt("door", "c", "2")
        .await
        .unwrap();
    assert_eq!(h.messages.thread("door").unwrap().len(), 2);
    assert_eq!(h.inbox.written().len(), 1);
}

#[tokio::test]
async fn a35_final_removal_still_drops_reserved_pending_messages() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.send(Actor::user(), "door", "queued").await;
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    h.rail.0.lock().unwrap().retain(|n| n.id != "door");
    h.ctx.bus.emit(Actor::daemon(), EventData::RailChanged);
    h.status("1", "2", Kind::Done).await;
    let message = &h.messages.thread("door").unwrap()[0];
    assert_eq!(message.status, MessageStatus::Dropped);
    assert_eq!(message.reason, Some(Reason::ReceiverGone));
    assert!(h.messages.release_restart("door", "c", "2").await.is_err());
    assert!(h.inbox.written().is_empty());
}

#[tokio::test]
async fn a35_first_prompt_events_are_emitted_once_before_queue_delivery() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let queued = h.send(Actor::user(), "door", "queued").await;
    h.messages
        .reserve_restart("door", "c", Some("rewound"))
        .await
        .unwrap();
    h.next();
    let mut events = h.ctx.bus.subscribe();
    let note = h
        .messages
        .record_restart_prompt("door", "c", "2")
        .await
        .unwrap();
    h.messages
        .record_restart_prompt("door", "c", "2")
        .await
        .unwrap();
    h.messages.release_restart("door", "c", "2").await.unwrap();
    let mut observed = Vec::new();
    while let Ok(event) = events.try_recv() {
        match event.data {
            EventData::MessageSent(m) => observed.push(("sent", m.id)),
            EventData::MessageDelivered(m) => observed.push(("delivered", m.id)),
            _ => {}
        }
    }
    assert_eq!(
        observed,
        vec![
            ("sent", note.id),
            ("delivered", note.id),
            ("delivered", queued.id)
        ]
    );
}

#[tokio::test]
async fn a35_a_question_waits_through_restart() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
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
    h.messages.reserve_restart("door", "c", None).await.unwrap();
    h.send(Actor::daemon(), "skipped", "settle").await;
    let before = h.messages.thread("door").unwrap();
    assert_eq!(before.len(), 1);
    assert_eq!(before[0].status, MessageStatus::Pending);
    h.next();
    h.messages.release_restart("door", "c", "2").await.unwrap();
    h.send(Actor::daemon(), "skipped", "settle again").await;
    let after = h.messages.thread("door").unwrap();
    assert_eq!(after.len(), 1);
    assert_eq!(after[0].status, MessageStatus::Delivered);
    assert_eq!(texts(&h.inbox), ["which?"]);
}

#[tokio::test]
async fn a35_reservation_waits_for_an_already_accepted_prompt_to_finish() {
    reservation_waits_for_prompt(false).await;
}

#[tokio::test]
async fn a35_retirement_waits_for_an_already_accepted_prompt_to_finish() {
    reservation_waits_for_prompt(true).await;
}

async fn reservation_waits_for_prompt(retiring: bool) {
    let dir = tempfile::tempdir().unwrap();
    let rail = FakeRail::new(vec![agent_node("door", Kind::Working)]);
    let bus = Bus::new();
    let entered = Arc::new(tokio::sync::Notify::new());
    let finish = Arc::new(tokio::sync::Notify::new());
    let messages = Messages::open(dir.path(), bus.clone(), rail.clone()).unwrap();
    messages.set_inbox(Arc::new(GatedInbox {
        inbox: fake_inbox(&messages, true),
        entered: entered.clone(),
        release: finish.clone(),
    }));
    let ctx = Ctx {
        actor: Actor::user(),
        bus: bus.clone(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    finish.notify_one();
    messages
        .call(
            &ctx,
            "message.send",
            json!({"to":"door","kind":"note","body":"in flight"}),
        )
        .await
        .unwrap();
    entered.notified().await;
    bus.emit(
        Actor::daemon(),
        EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
            end: None,
            ended: false,
            id: "door".into(),
            attempt: contracts::agent::Ordinal::parse("1").unwrap(),
            status_revision: contracts::agent::Ordinal::parse("2").unwrap(),
            status: Status {
                kind: Kind::Idle,
                label: "idle".into(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            },
        })),
    );
    tokio::time::timeout(std::time::Duration::from_secs(3), entered.notified())
        .await
        .unwrap();
    let reservation = async {
        if retiring {
            messages.reserve_retirement("door", "c").await
        } else {
            messages.reserve_restart("door", "c", None).await
        }
    };
    tokio::pin!(reservation);
    assert!(
        tokio::time::timeout(std::time::Duration::from_millis(20), &mut reservation)
            .await
            .is_err()
    );
    finish.notify_one();
    reservation.await.unwrap();
    assert_eq!(
        messages.thread("door").unwrap()[0].status,
        MessageStatus::Delivered
    );
}

#[tokio::test]
async fn a35_acknowledged_first_prompt_can_be_recorded_after_its_attempt_stopped() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    h.messages
        .reserve_restart("door", "c", Some("rewound"))
        .await
        .unwrap();
    h.next();
    *h.fail.lock().unwrap() = Some("record_restart_prompt".into());
    assert!(
        h.messages
            .record_restart_prompt("door", "c", "2")
            .await
            .is_err()
    );
    h.rail.0.lock().unwrap()[0]
        .door_mut()
        .unwrap()
        .status
        .as_mut()
        .unwrap()
        .kind = Kind::Done;
    let note = h
        .messages
        .record_restart_prompt("door", "c", "2")
        .await
        .unwrap();
    assert_eq!(note.status, MessageStatus::Delivered);
    assert_eq!(
        h.messages
            .record_restart_prompt("door", "c", "2")
            .await
            .unwrap(),
        note
    );
    assert_eq!(h.messages.thread("door").unwrap().len(), 1);
    assert!(h.inbox.written().is_empty());
}

mod retirement;

#[tokio::test]
async fn dcl8_stopped_and_crashed_door_keep_backlog_across_restart() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let first = h.send(Actor::user(), "door", "one").await;
    let second = h.send(Actor::user(), "door", "two").await;
    let stopped = |kind| {
        edit(workstream(agent_node("door", kind)), |door| {
            door.terminal_id = None;
        })
    };
    let pending = |h: &RestartHarness| {
        h.messages
            .thread("door")
            .unwrap()
            .iter()
            .map(|m| (m.id, m.status))
            .collect::<Vec<_>>()
    };
    let backlog = vec![
        (first.id, MessageStatus::Pending),
        (second.id, MessageStatus::Pending),
    ];
    for kind in [Kind::Done, Kind::Error] {
        h.rail.0.lock().unwrap()[0] = stopped(kind);
        h.status("1", "2", kind).await;
        assert_eq!(pending(&h), backlog, "{kind:?}");
    }
    drop(h);
    let h = RestartHarness::new(dir.path());
    h.rail.0.lock().unwrap()[0] = stopped(Kind::Done);
    h.ctx.bus.emit(Actor::daemon(), EventData::RailChanged);
    h.status("1", "3", Kind::Done).await;
    assert_eq!(pending(&h), backlog);
    assert!(h.inbox.written().is_empty());
    h.rail.0.lock().unwrap()[0] = at(workstream(agent_node("door", Kind::Idle)), "2", "2");
    h.status("2", "2", Kind::Idle).await;
    assert_eq!(texts(&h.inbox), ["one", "two"]);
    assert_eq!(
        h.messages
            .thread("door")
            .unwrap()
            .iter()
            .map(|m| (m.id, m.status))
            .collect::<Vec<_>>(),
        vec![
            (first.id, MessageStatus::Delivered),
            (second.id, MessageStatus::Delivered)
        ]
    );
}

#[tokio::test]
async fn u7191j_a_restart_a_crash_left_holds_nothing_back_once_its_agent_runs() {
    for (attempt, reattached) in [("2", true), ("3", false)] {
        let dir = tempfile::tempdir().unwrap();
        let h = RestartHarness::new(dir.path());
        let queued = h.send(Actor::user(), "door", "queued").await;
        h.messages
            .reserve_restart("door", "c", Some("first"))
            .await
            .unwrap();
        let typing = crate::restart::SessionRestart::Typing {
            attempt: "2".into(),
        };
        h.messages.set_session_restart("door", "c", typing).unwrap();
        drop(h);
        let h = RestartHarness::new(dir.path());
        let live = at(agent_node("door", Kind::Idle), attempt, "2");
        h.rail.0.lock().unwrap()[0] = if reattached {
            live.clone()
        } else {
            agent_node("door", Kind::Done)
        };
        h.messages.recover().await.unwrap();
        h.rail.0.lock().unwrap()[0] = live;
        h.status(attempt, "2", Kind::Idle).await;
        assert_eq!(h.inbox.written(), [queued.id], "Attempt {attempt}");
        assert!(matches!(
            h.messages.session_restart("door", "c").unwrap(),
            Some((_, crate::restart::SessionRestart::Typing { .. }))
        ));
    }
}

#[tokio::test]
async fn u7191j_a_restart_that_gave_up_holds_nothing_back_after_the_next_turn_starts() {
    let dir = tempfile::tempdir().unwrap();
    let h = RestartHarness::new(dir.path());
    let queued = h.send(Actor::user(), "door", "queued").await;
    h.messages
        .reserve_restart("door", "c", Some("first"))
        .await
        .unwrap();
    h.next();
    h.status("2", "2", Kind::Working).await;
    h.status("2", "2", Kind::Idle).await;
    assert!(h.inbox.written().is_empty(), "the restart still runs");
    h.messages.leave_restart("door");
    h.status("2", "2", Kind::Working).await;
    h.status("2", "2", Kind::Idle).await;
    assert_eq!(h.inbox.written(), [queued.id]);
}
