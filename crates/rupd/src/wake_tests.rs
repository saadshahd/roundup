use super::*;
use std::time::Duration;

#[test]
fn c6629b_a_bad_wake_ids_list_fails_to_parse() {
    let ids =
        |n: usize| serde_json::json!({"ids": (0..n).map(|i| i.to_string()).collect::<Vec<_>>()});
    for bad in [0, 21] {
        let err = super::parse_request(ids(bad)).unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS);
        assert!(err.message.contains("ids must name 1 to 20 Agents"));
    }
    for good in [1, 20] {
        assert_eq!(super::parse_request(ids(good)).unwrap().ids.len(), good);
    }
}

#[test]
fn dcl3e_wake_why_carries_the_hold_label() {
    let labels = vec!["working".to_owned(), "waiting on `npm test`".to_owned()];
    assert_eq!(
        why_working(labels),
        "already working, waiting on `npm test`"
    );
    assert_eq!(why_working(vec!["working".into()]), "already working");
}

async fn settle() {
    for _ in 0..16 {
        tokio::task::yield_now().await;
    }
    tokio::task::spawn_blocking(|| std::thread::sleep(std::time::Duration::from_millis(50)))
        .await
        .unwrap();
}

fn working_node(id: &str, name: &str, since: i64) -> RailNode {
    serde_json::from_value(serde_json::json!({
        "id": id, "kind": "agent", "name": name, "parent": null, "order": 0,
        "status": { "kind": "working", "label": "working", "since": since, "finished": "0" },
        "attempt": "1", "status_revision": "1",
        "terminal_id": format!("t-{id}"), "worktree": null, "can_resume": false, "yolo": false,
        "channel": null, "stray": [], "model": null, "effort": null, "work": null, "auto": false
    }))
    .unwrap()
}

fn waker_of(daemon: &crate::Daemon, messages: &Arc<messages::Messages>) -> Waker {
    Waker {
        agents: Arc::clone(&daemon.agents),
        reader: daemon.reader(),
        messages: Arc::clone(messages),
        digests: Arc::clone(&daemon.digests),
        bus: daemon.bus.clone(),
        gate: Arc::clone(&daemon.wake_gate),
        notify: Arc::clone(&daemon.wake_notify),
        relist: Arc::clone(&daemon.relist),
        clock_file: None,
        todos: Arc::clone(&daemon.todos),
        ctx: Arc::new(daemon.ctx(Actor::daemon())),
    }
}

#[tokio::test(start_paused = true)]
async fn b56b_a_finish_the_daemon_holds_at_the_due_time_fires_without_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let base_ms: i64 = 1_000_000;
    let clock: messages::Clock = Arc::new(move || base_ms + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", base_ms));
        nodes.push(working_node("2", "alpha", base_ms));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let asked = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: Some(5),
            },
        )
        .await
        .unwrap();
    assert!(!asked.fired);
    settle().await;

    {
        let mut nodes = state.nodes.lock();
        let alpha = nodes.iter_mut().find(|node| node.id == "2").unwrap();
        alpha.door_mut().unwrap().status.as_mut().unwrap().kind = Kind::Idle;
    }
    tokio::time::advance(Duration::from_secs(5 * 60)).await;
    settle().await;
    assert!(messages.wakes().unwrap().is_empty());
    let notes: Vec<contracts::message::Message> = daemon
        .reader()
        .call(
            "message",
            "message.list",
            serde_json::json!({"to": "1"}),
            Actor::daemon(),
        )
        .await
        .unwrap();
    assert_eq!(notes.len(), 1);
    assert!(notes[0].body.starts_with("[wake]\n"), "{}", notes[0].body);
    assert!(!notes[0].body.contains("deadline"), "{}", notes[0].body);

    task.abort();
}

#[tokio::test(start_paused = true)]
async fn b56b_one_timer_serves_the_earliest_request() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let base_ms: i64 = 1_000_000;
    let clock: messages::Clock = Arc::new(move || base_ms + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", base_ms));
        nodes.push(working_node("2", "alpha", base_ms));
        nodes.push(working_node("3", "beta", base_ms));
        nodes.push(working_node("4", "gamma", base_ms));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    assert_eq!(
        waker.armed_due().await,
        None,
        "no timer with no open request"
    );

    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let r10 = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: Some(10),
            },
        )
        .await
        .unwrap();
    assert!(!r10.fired);
    settle().await;
    assert_eq!(waker.armed_due().await, Some(base_ms + 10 * 60_000));

    let r3 = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["3".into()],
                any: None,
                within: Some(3),
            },
        )
        .await
        .unwrap();
    assert!(!r3.fired);
    settle().await;
    assert_eq!(
        waker.armed_due().await,
        Some(base_ms + 3 * 60_000),
        "earlier request re-arms the single timer"
    );

    let r6 = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["4".into()],
                any: None,
                within: Some(6),
            },
        )
        .await
        .unwrap();
    assert!(!r6.fired);
    settle().await;
    assert_eq!(
        waker.armed_due().await,
        Some(base_ms + 3 * 60_000),
        "later request leaves the earliest timer intact"
    );

    tokio::time::advance(Duration::from_secs(3 * 60)).await;
    settle().await;
    assert_eq!(messages.wakes().unwrap().len(), 2);
    assert_eq!(waker.armed_due().await, Some(base_ms + 6 * 60_000));

    tokio::time::advance(Duration::from_secs(3 * 60)).await;
    settle().await;
    assert_eq!(messages.wakes().unwrap().len(), 1);
    assert_eq!(waker.armed_due().await, Some(base_ms + 10 * 60_000));

    tokio::time::advance(Duration::from_secs(4 * 60)).await;
    settle().await;
    assert!(messages.wakes().unwrap().is_empty());
    assert_eq!(waker.armed_due().await, None);

    waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: Some(5),
            },
        )
        .await
        .unwrap();
    settle().await;
    assert!(waker.armed_due().await.is_some());
    state.nodes.lock().retain(|n| n.id != "1");
    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
    settle().await;
    assert!(messages.wakes().unwrap().is_empty());
    assert_eq!(waker.armed_due().await, None);

    task.abort();
}

#[tokio::test(start_paused = true)]
async fn t9432c_one_timer_serves_wake_requests_and_kill_dates() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let day = crate::kill::starts_at("2030-01-02").unwrap();
    let base_ms = day - 3_600_000;
    let clock: messages::Clock = Arc::new(move || base_ms + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", base_ms));
        nodes.push(working_node("2", "alpha", base_ms));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    assert_eq!(waker.armed_due().await, None, "nothing open, no timer");

    let call = |method: &'static str, params: serde_json::Value| {
        let reader = daemon.reader();
        async move {
            reader
                .call::<serde_json::Value>("todo", method, params, Actor::daemon())
                .await
                .unwrap()
        }
    };
    let later = call(
        "todo.create",
        serde_json::json!({"title": "later", "kill_on": "2030-01-04"}),
    )
    .await;
    settle().await;
    let jan4 = crate::kill::starts_at("2030-01-04").unwrap();
    assert_eq!(waker.armed_due().await, Some(jan4));
    let sooner = call(
        "todo.create",
        serde_json::json!({"title": "sooner", "kill_on": "2030-01-03"}),
    )
    .await;
    settle().await;
    let jan3 = crate::kill::starts_at("2030-01-03").unwrap();
    assert_eq!(
        waker.armed_due().await,
        Some(jan3),
        "an earlier date re-arms the one timer"
    );

    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: Some(10),
            },
        )
        .await
        .unwrap();
    settle().await;
    assert_eq!(
        waker.armed_due().await,
        Some(base_ms + 10 * 60_000),
        "a request due before every date is the one timer"
    );
    tokio::time::advance(Duration::from_secs(11 * 60)).await;
    settle().await;
    assert!(messages.wakes().unwrap().is_empty());
    assert_eq!(waker.armed_due().await, Some(jan3), "re-armed for the date");

    call(
        "todo.update",
        serde_json::json!({"id": sooner["id"], "kill_on": "2030-01-05"}),
    )
    .await;
    settle().await;
    assert_eq!(
        waker.armed_due().await,
        Some(jan4),
        "an update that moves the earliest date sets the timer again"
    );
    call("todo.complete", serde_json::json!({"id": later["id"]})).await;
    settle().await;
    assert_eq!(
        waker.armed_due().await,
        Some(crate::kill::starts_at("2030-01-05").unwrap()),
        "completing the earliest Todo sets the timer again"
    );
    call(
        "todo.delete",
        serde_json::json!({"operation": "t9432c", "ids": [sooner["id"]]}),
    )
    .await;
    settle().await;
    assert_eq!(waker.armed_due().await, None, "no date left, no timer");

    let last = call(
        "todo.create",
        serde_json::json!({"title": "last", "kill_on": "2030-01-03"}),
    )
    .await;
    settle().await;
    tokio::time::advance(Duration::from_secs(25 * 3_600)).await;
    settle().await;
    assert_eq!(waker.armed_due().await, None, "a firing leaves no timer");
    assert!(daemon.todos.unfired_kills().unwrap().is_empty());
    assert_eq!(last["kill_on"], "2030-01-03");

    task.abort();
}

fn set_kind(state: &crate::test_support::ReplyState, id: &str, kind: Kind) {
    let mut nodes = state.nodes.lock();
    let node = nodes.iter_mut().find(|node| node.id == id).unwrap();
    node.door_mut().unwrap().status.as_mut().unwrap().kind = kind;
}

#[tokio::test(start_paused = true)]
async fn b48a_a_wake_on_a_needs_you_agent_waits_while_the_callers_message_is_pending() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let clock: messages::Clock = Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", 1_000_000));
        nodes.push(working_node("2", "alpha", 1_000_000));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let sent: contracts::message::Message = daemon
        .reader()
        .call(
            "message",
            "message.send",
            serde_json::json!({"to": "2", "kind": "question", "body": "ready?"}),
            waiter.clone(),
        )
        .await
        .unwrap();
    assert_eq!(sent.status, contracts::message::MessageStatus::Pending);
    set_kind(&state, "2", Kind::NeedsYou);
    let params = || WakeParams {
        ids: vec!["2".into()],
        any: None,
        within: None,
    };
    let asked = waker.ask(&waiter, params()).await.unwrap();
    assert!(!asked.fired);
    assert_eq!(messages.wakes().unwrap().len(), 1);

    let other = Actor {
        kind: ActorKind::Agent,
        id: "3".into(),
        parent: None,
    };
    state
        .nodes
        .lock()
        .push(working_node("3", "stranger", 1_000_000));
    assert!(waker.ask(&other, params()).await.unwrap().fired);
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn b48a_the_wake_fires_once_the_message_is_delivered_or_c_leaves_needs_you() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let clock: messages::Clock = Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", 1_000_000));
        nodes.push(working_node("2", "alpha", 1_000_000));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let _: contracts::message::Message = daemon
        .reader()
        .call(
            "message",
            "message.send",
            serde_json::json!({"to": "2", "kind": "question", "body": "ready?"}),
            waiter.clone(),
        )
        .await
        .unwrap();
    set_kind(&state, "2", Kind::NeedsYou);
    let asked = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: None,
            },
        )
        .await
        .unwrap();
    assert!(!asked.fired);
    assert_eq!(messages.wakes().unwrap().len(), 1);

    set_kind(&state, "2", Kind::Idle);
    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
    settle().await;
    assert!(messages.wakes().unwrap().is_empty());
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn b48a_a_needs_you_agent_without_a_pending_message_still_fires_a_wake() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let clock: messages::Clock = Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", 1_000_000));
        nodes.push(working_node("2", "alpha", 1_000_000));
    }
    set_kind(&state, "2", Kind::NeedsYou);
    let waker = waker_of(&daemon, &messages);
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let asked = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: None,
            },
        )
        .await
        .unwrap();
    assert!(asked.fired);
}

async fn b9990a_leave_pending_while_needs_you(deliver: bool) {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let clock: messages::Clock = Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", 1_000_000));
        nodes.push(working_node("2", "alpha", 1_000_000));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let sent: contracts::message::Message = daemon
        .reader()
        .call(
            "message",
            "message.send",
            serde_json::json!({"to": "2", "kind": "question", "body": "ready?"}),
            waiter.clone(),
        )
        .await
        .unwrap();
    set_kind(&state, "2", Kind::NeedsYou);
    let asked = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: None,
                within: None,
            },
        )
        .await
        .unwrap();
    assert!(!asked.fired);
    assert_eq!(messages.wakes().unwrap().len(), 1);

    let db = rusqlite::Connection::open(daemon.project.join("project.db")).unwrap();
    let changed = db
        .execute(
            "UPDATE messages SET status = ?2 WHERE id = ?1 AND status = 'pending'",
            rusqlite::params![sent.id, if deliver { "delivered" } else { "dropped" }],
        )
        .unwrap();
    assert_eq!(changed, 1);
    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
    settle().await;
    daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
    settle().await;

    let stored: contracts::message::Message = daemon
        .reader()
        .call(
            "message",
            "message.get",
            serde_json::json!({"id": sent.id}),
            waiter.clone(),
        )
        .await
        .unwrap();
    assert_ne!(stored.status, contracts::message::MessageStatus::Pending);
    assert!(messages.wakes().unwrap().is_empty());
    let notes: Vec<contracts::message::Message> = daemon
        .reader()
        .call(
            "message",
            "message.list",
            serde_json::json!({"to": "1"}),
            Actor::daemon(),
        )
        .await
        .unwrap();
    let wakes = notes
        .iter()
        .filter(|n| n.body.starts_with("[wake]\n"))
        .count();
    assert_eq!(wakes, 1, "{notes:?}");
    task.abort();
}

#[tokio::test(start_paused = true)]
async fn b9990a_the_wake_fires_once_when_the_message_is_delivered_while_needs_you() {
    b9990a_leave_pending_while_needs_you(true).await;
}

#[tokio::test(start_paused = true)]
async fn b9990a_the_wake_fires_once_when_the_message_is_dropped_while_needs_you() {
    b9990a_leave_pending_while_needs_you(false).await;
}

#[tokio::test(start_paused = true)]
async fn ay19_a_wake_never_fires_idle_while_the_child_is_working() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let clock: messages::Clock = Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    {
        let mut nodes = state.nodes.lock();
        nodes.clear();
        nodes.push(working_node("1", "waiter", 1_000_000));
        nodes.push(working_node("2", "alpha", 1_000_000));
    }
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let asked = waker
        .ask(
            &waiter,
            WakeParams {
                ids: vec!["2".into()],
                any: Some(true),
                within: Some(15),
            },
        )
        .await
        .unwrap();
    assert!(!asked.fired);
    assert_eq!(asked.why.as_deref(), Some("already working"));

    daemon.bus.emit(
        Actor::daemon(),
        EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
            ended: false,
            end: None,
            id: "2".into(),
            attempt: contracts::agent::Ordinal::first(),
            status_revision: contracts::agent::Ordinal::parse("2").unwrap(),
            status: contracts::Status {
                kind: Kind::Idle,
                label: "idle".into(),
                since: 1_000_001,
                finished: "1".into(),
                waiting: None,
            },
        })),
    );
    settle().await;
    tokio::time::advance(Duration::from_secs(15 * 60)).await;
    settle().await;

    let notes: Vec<contracts::message::Message> = daemon
        .reader()
        .call(
            "message",
            "message.list",
            serde_json::json!({"to": "1"}),
            Actor::daemon(),
        )
        .await
        .unwrap();
    assert!(
        notes.iter().all(|note| !note.body.contains("is idle")),
        "{notes:?}"
    );

    task.abort();
}

#[tokio::test(start_paused = true)]
async fn b56e_a_deadline_that_passed_while_the_mac_slept_fires_on_waking() {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let slept = Arc::new(std::sync::atomic::AtomicI64::new(0));
    let clock: messages::Clock = {
        let slept = Arc::clone(&slept);
        Arc::new(move || {
            origin.elapsed().as_millis() as i64 + slept.load(std::sync::atomic::Ordering::SeqCst)
        })
    };
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    *state.nodes.lock() = vec![
        working_node("1", "waiter", 0),
        working_node("2", "alpha", 0),
    ];
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let asked = WakeParams {
        ids: vec!["2".into()],
        any: None,
        within: Some(20),
    };
    assert!(!waker.ask(&waiter, asked).await.unwrap().fired);
    settle().await;

    slept.store(8 * 3_600_000, std::sync::atomic::Ordering::SeqCst);
    tokio::time::advance(Duration::from_secs(31)).await;
    settle().await;

    assert!(messages.wakes().unwrap().is_empty());
    task.abort();
}

#[test]
fn b56a_within_outside_1_to_1440_is_invalid_params_and_saves_nothing() {
    let asked = |within: serde_json::Value| {
        super::parse_request(serde_json::json!({"ids": ["a"], "within": within}))
    };
    for bad in [0.into(), 1441.into(), (-3).into(), 1.5.into()] {
        let err = asked(bad).unwrap_err();
        assert_eq!(err.code, rpc::code::INVALID_PARAMS, "{err}");
    }
    for good in [1, 1440] {
        assert_eq!(asked(good.into()).unwrap().within, Some(good));
    }
}

fn ended_node(id: &str, name: &str, by: &str) -> RailNode {
    let mut node = serde_json::to_value(working_node(id, name, 1_000_000)).unwrap();
    node["status"]["kind"] = if by == "asleep" { "idle" } else { "done" }.into();
    node["terminal_id"] = serde_json::Value::Null;
    node["can_resume"] = true.into();
    node["ended_by"] = by.into();
    serde_json::from_value(node).unwrap()
}

async fn fires_for_a_waiter_ended(by: &str, on_deadline: bool) -> bool {
    let dir = tempfile::tempdir().unwrap();
    let origin = tokio::time::Instant::now();
    let clock: messages::Clock = Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
    let (daemon, _watchers, state, messages) =
        crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
    *state.nodes.lock() = vec![
        working_node("1", "waiter", 1_000_000),
        working_node("2", "alpha", 1_000_000),
    ];
    let waker = waker_of(&daemon, &messages);
    let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
    settle().await;
    let waiter = Actor {
        kind: ActorKind::Agent,
        id: "1".into(),
        parent: None,
    };
    let params = WakeParams {
        ids: vec!["2".into()],
        any: None,
        within: Some(5),
    };
    assert!(!waker.ask(&waiter, params).await.unwrap().fired);
    state.nodes.lock()[0] = ended_node("1", "waiter", by);
    if on_deadline {
        tokio::time::advance(Duration::from_secs(5 * 60)).await;
    } else {
        set_kind(&state, "2", Kind::Idle);
        daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
    }
    settle().await;
    let fired = messages.wakes().unwrap().is_empty();
    task.abort();
    fired
}

#[tokio::test(start_paused = true)]
async fn ise8838g_an_idle_ended_waiter_is_woken_on_the_deadline_and_on_a_finish() {
    for on_deadline in [true, false] {
        assert!(
            fires_for_a_waiter_ended("asleep", on_deadline).await,
            "{on_deadline}"
        );
        assert!(
            !fires_for_a_waiter_ended("user_stop", on_deadline).await,
            "{on_deadline}"
        );
    }
}

#[tokio::test(start_paused = true)]
async fn ap2b_a_wake_reaches_a_waiter_resting_at_done_and_not_an_ended_one() {
    for (terminal, told) in [(Some("t-1"), 1), (None, 0)] {
        let dir = tempfile::tempdir().unwrap();
        let origin = tokio::time::Instant::now();
        let clock: messages::Clock =
            Arc::new(move || 1_000_000 + origin.elapsed().as_millis() as i64);
        let (daemon, _watchers, state, messages) =
            crate::test_support::reply_daemon_with(dir.path(), false, clock, Arc::new(|_| Ok(())));
        *state.nodes.lock() = vec![
            working_node("1", "waiter", 1_000_000),
            working_node("2", "alpha", 1_000_000),
        ];
        let waker = waker_of(&daemon, &messages);
        let task = tokio::spawn(waker.clone().run(daemon.bus.subscribe()));
        settle().await;
        let waiter = Actor {
            kind: ActorKind::Agent,
            id: "1".into(),
            parent: None,
        };
        let asked = WakeParams {
            ids: vec!["2".into()],
            any: None,
            within: Some(5),
        };
        assert!(!waker.ask(&waiter, asked).await.unwrap().fired);
        settle().await;
        for node in state.nodes.lock().iter_mut() {
            let waits = node.id == "1";
            let door = node.door_mut().unwrap();
            door.status.as_mut().unwrap().kind = if waits { Kind::Done } else { Kind::Idle };
            if waits {
                door.terminal_id = terminal.map(str::to_owned);
            }
        }
        tokio::time::advance(Duration::from_secs(5 * 60)).await;
        settle().await;
        let notes: Vec<contracts::message::Message> = daemon
            .reader()
            .call(
                "message",
                "message.list",
                serde_json::json!({"to": "1"}),
                Actor::daemon(),
            )
            .await
            .unwrap();
        assert_eq!(notes.len(), told, "{terminal:?}");
        task.abort();
    }
}
