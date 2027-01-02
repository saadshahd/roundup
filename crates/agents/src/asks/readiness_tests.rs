#![allow(clippy::disallowed_methods)]
use super::*;
use crate::steer_error::SteerError;
use crate::tests::{Watched, owner_agents};
use std::io::Write;
use tokio::sync::mpsc;

struct Input(mpsc::UnboundedSender<Vec<u8>>);
impl Write for Input {
    fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
        self.0.send(bytes.to_vec()).unwrap();
        Ok(bytes.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}
struct Unused;
#[async_trait]
impl Placement for Unused {
    async fn call(&self, _: &str, _: &Request) -> Result<Vec<placement::AskPart>, String> {
        panic!("explicit recipient needs no placement")
    }
}

async fn fixture() -> (Watched, Asks, Ctx, mpsc::UnboundedReceiver<Vec<u8>>) {
    let mut w = Watched::named();
    let _ = (&mut w.watcher).await;
    let (tx, rx) = mpsc::unbounded_channel();
    let terminals = Terminals::open(w._dir.path(), w.shared.bus.clone())
        .unwrap()
        .with_test_input(Input(tx));
    let mut shared = Arc::into_inner(w.shared).unwrap();
    shared.terminals = Arc::new(terminals);
    w.shared = Arc::new_cyclic(|me| {
        shared.me = me.clone();
        shared
    });
    rusqlite::Connection::open(w._dir.path().join("agents.db"))
        .unwrap()
        .execute(
            "UPDATE nodes SET kind='workstream', terminal_id='1' WHERE id=7013",
            [],
        )
        .unwrap();
    w.shared
        .observe(
            Actor::daemon(),
            "7013",
            "1",
            Observation::Signal(serde_json::json!({"hook_event_name":"Stop"})),
        )
        .unwrap();
    let agents = Arc::new(owner_agents(w.shared.clone(), w._dir.path()));
    let asks = Asks::open(
        w._dir.path(),
        w.shared.bus.clone(),
        agents,
        Arc::new(Unused),
    )
    .unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: w.shared.bus.clone(),
        touches: Arc::new(provenance::Touches::open(w._dir.path()).unwrap()),
    };
    (w, asks, ctx, rx)
}

#[tokio::test]
async fn a4899a_an_already_idle_door_takes_the_queued_part_without_another_event() {
    for blocked in [false, true] {
        let (w, asks, ctx, mut input) = fixture().await;
        if blocked {
            crate::core::State::of(&w.shared).set_waits(HashMap::from([("7013".into(), 4)]));
        }
        let mut events = ctx.bus.subscribe();
        asks.call(
            &ctx,
            "ask.send",
            serde_json::json!({
                "text":"hello café\n  🚀", "workstream":"7013"
            }),
        )
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_millis(500), async {
            assert_eq!(
                input.recv().await.unwrap(),
                "\x1b[200~hello café\n  🚀\x1b[201~".as_bytes()
            );
            assert_eq!(input.recv().await.unwrap(), b"\r");
            loop {
                if let EventData::AskChanged { ask } = events.recv().await.unwrap().data
                    && ask.parts[0].state == State::Typed
                {
                    break;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("no delivery for blocked={blocked}"));
        assert!(input.try_recv().is_err());
        assert_eq!(
            w.shared
                .runs()
                .agent("7013")
                .and_then(|agent| agent.facts.wait),
            blocked.then_some(4)
        );
    }
}

#[tokio::test]
async fn a4899a_readiness_at_the_wait_boundary_is_not_lost() {
    for first_pending in [false, true] {
        let (w, asks, ctx, mut input) = fixture().await;
        if first_pending {
            if let Some(Slot::Running(run)) = w.shared.runs().slot_mut("7013") {
                run.first_mut().set_pending(true);
            }
        } else {
            w.shared
                .observe(
                    Actor::daemon(),
                    "7013",
                    "1",
                    Observation::Signal(serde_json::json!({"hook_event_name":"UserPromptSubmit"})),
                )
                .unwrap();
        }
        let refused = w
            .shared
            .clone()
            .prompt("7013", "stale input", Some("earlier"), true, false, None)
            .await;
        assert!(matches!(
            refused,
            Err(SteerError::Refused(PromptError::NotFound { .. }))
        ));
        assert!(input.try_recv().is_err());
        let shared = w.shared.clone();
        *asks.shared.before_wait.lock().unwrap() = Some(Box::new(move || {
            if first_pending {
                if let Some(Slot::Running(run)) = shared.runs().slot_mut("7013") {
                    run.first_mut().set_pending(false);
                }
                shared.events.observed.notify_waiters();
            } else {
                shared
                    .observe(
                        Actor::daemon(),
                        "7013",
                        "1",
                        Observation::Signal(serde_json::json!({"hook_event_name":"Stop"})),
                    )
                    .unwrap();
            }
        }));
        let mut events = ctx.bus.subscribe();
        asks.call(
            &ctx,
            "ask.send",
            serde_json::json!({
                "text":"boundary", "workstream":"7013"
            }),
        )
        .await
        .unwrap();
        tokio::time::timeout(Duration::from_millis(500), async {
            assert_eq!(input.recv().await.unwrap(), b"\x1b[200~boundary\x1b[201~");
            assert_eq!(input.recv().await.unwrap(), b"\r");
            loop {
                if let EventData::AskChanged { ask } = events.recv().await.unwrap().data
                    && ask.parts[0].state == State::Typed
                {
                    break;
                }
            }
        })
        .await
        .unwrap_or_else(|_| panic!("lost readiness with first_pending={first_pending}"));
        assert!(input.try_recv().is_err());
    }
}

#[tokio::test]
async fn a9543d_a_queued_part_outlives_a_store_that_cannot_save() {
    let (w, asks, ctx, mut input) = fixture().await;
    let signal = |name: &'static str| {
        let shared = w.shared.clone();
        move || {
            let signal = Observation::Signal(serde_json::json!({"hook_event_name": name}));
            shared
                .observe(Actor::daemon(), "7013", "1", signal)
                .unwrap();
        }
    };
    signal("UserPromptSubmit")();
    let other = rusqlite::Connection::open(w._dir.path().join("agents.db")).unwrap();
    let store = asks.shared.clone();
    let stop = signal("Stop");
    *asks.shared.before_wait.lock().unwrap() = Some(Box::new(move || {
        stop();
        store
            .store()
            .unwrap()
            .0
            .busy_timeout(Duration::ZERO)
            .unwrap();
        other.execute_batch("BEGIN IMMEDIATE").unwrap();
        tokio::spawn(async move {
            tokio::time::sleep(STORE_RETRY / 2).await;
            other.execute_batch("ROLLBACK").unwrap();
        });
    }));
    let send = serde_json::json!({"text":"kept", "workstream":"7013"});
    asks.call(&ctx, "ask.send", send).await.unwrap();
    tokio::time::timeout(STORE_RETRY * 4, async {
        assert_eq!(input.recv().await.unwrap(), b"\x1b[200~kept\x1b[201~");
        assert_eq!(input.recv().await.unwrap(), b"\r");
    })
    .await
    .expect("the part is typed once the store saves again");
    assert_eq!(
        asks.shared.store().unwrap().list().unwrap()[0].parts[0].state,
        State::Typed
    );
}

#[tokio::test]
async fn a4899a_an_unacknowledged_steer_releases_input_without_replay() {
    let (w, asks, ctx, mut input) = fixture().await;
    let agents = asks.shared.agents.clone();
    let earlier = tokio::spawn(async move { agents.prompt("7013", Steer::User("earlier")).await });
    assert_eq!(input.recv().await.unwrap(), b"\x1b[200~earlier\x1b[201~");
    assert_eq!(input.recv().await.unwrap(), b"\r");
    tokio::time::pause();
    let (waiting, waited) = oneshot::channel();
    *asks.shared.before_wait.lock().unwrap() = Some(Box::new(move || {
        waiting.send(()).unwrap();
    }));
    asks.call(
        &ctx,
        "ask.send",
        serde_json::json!({"text":"later", "workstream":"7013"}),
    )
    .await
    .unwrap();
    waited.await.unwrap();
    tokio::time::advance(w.shared.steer_bound).await;
    assert_eq!(input.recv().await.unwrap(), b"\r");
    tokio::time::advance(w.shared.receipt_bound).await;
    assert!(matches!(
        earlier.await.unwrap(),
        Err(PromptError::NotAccepted { .. })
    ));
    tokio::time::timeout(Duration::from_millis(500), async {
        assert_eq!(input.recv().await.unwrap(), b"\x1b[200~later\x1b[201~");
        assert_eq!(input.recv().await.unwrap(), b"\r");
    })
    .await
    .expect("clearing the old Steer must wake queued input");
    assert!(input.try_recv().is_err());
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn tg5_blocked_never_typed() {
    let (w, asks, _ctx, mut input) = fixture().await;
    let (hold, release) = std::sync::mpsc::channel::<()>();
    let (entered, in_queue) = oneshot::channel();
    let terminals = w.shared.terminals.clone();
    let ahead = tokio::spawn(async move {
        terminals
            .write_with("1", move |_| {
                entered.send(()).unwrap();
                release.recv().unwrap();
                Ok(())
            })
            .await
    });
    in_queue.await.unwrap();
    let agents = asks.shared.agents.clone();
    let message = tokio::spawn(async move { agents.prompt("7013", Steer::Message("hi")).await });
    std::thread::sleep(Duration::from_millis(200));
    w.shared
        .observe(
            Actor::daemon(),
            "7013",
            "1",
            Observation::Signal(serde_json::json!({
                "hook_event_name":"PermissionRequest",
                "tool_name":"Bash",
                "tool_input":{"command":"rm x"}
            })),
        )
        .unwrap();
    hold.send(()).unwrap();
    ahead.await.unwrap().unwrap();
    let refused = message.await.unwrap();
    let kind = w.shared.runs().slot("7013").and_then(|slot| match slot {
        Slot::Running(run) => run.view().status.as_ref().map(|s| s.kind),
        _ => None,
    });
    assert!(
        matches!(refused, Err(PromptError::Busy { kind, .. }) if kind != Kind::Idle),
        "{refused:?} at {kind:?}"
    );
    assert!(input.try_recv().is_err());
}

#[tokio::test]
async fn h11972_a_first_steer_past_the_door_bound_says_nothing_was_typed() {
    let (w, _asks, _ctx, mut input) = fixture().await;
    tokio::time::pause();
    let started = serde_json::json!({"hook_event_name":"SessionStart"});
    w.shared
        .observe(Actor::daemon(), "7013", "1", Observation::Signal(started))
        .unwrap();
    tokio::time::advance(START_DOOR_ACK_BOUND + Duration::from_millis(1)).await;
    let first = PromptRecord {
        attempt: Some("1".into()),
        revision: None,
        written: None,
        retry_enter: true,
    };
    let refused = w
        .shared
        .prompt("7013", "late", None, true, false, Some(first))
        .await
        .unwrap_err();
    let err = RpcError::from(PromptError::from(refused));
    assert_eq!(err.code, rpc::code::NOT_ACCEPTED);
    assert!(err.message.contains("sad"), "{}", err.message);
    assert!(err.message.contains("nothing was typed"), "{}", err.message);
    assert!(err.message.contains("a resend is safe"), "{}", err.message);
    assert!(
        !err.message.contains("may still be submitted"),
        "{}",
        err.message
    );
    assert!(input.try_recv().is_err());
}
