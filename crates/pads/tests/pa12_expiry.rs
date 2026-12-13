#![allow(clippy::unwrap_used)]
use contracts::pad::SettleClear;
use contracts::{Actor, ActorKind};
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

const DAY: i64 = 86_400_000;

fn ctx(actor: Actor) -> Ctx {
    Ctx {
        actor,
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    }
}

fn agent() -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    }
}

struct World {
    dir: tempfile::TempDir,
    pads: Arc<Pads>,
    now: Arc<AtomicI64>,
}

fn world() -> World {
    let dir = tempfile::tempdir().unwrap();
    let now = Arc::new(AtomicI64::new(1_000 * DAY));
    let clock = Arc::clone(&now);
    let pads = Arc::new(
        Pads::open(dir.path(), Bus::new())
            .unwrap()
            .with_clock(move || clock.load(Ordering::SeqCst)),
    );
    World { dir, pads, now }
}

impl World {
    async fn call(
        &self,
        actor: Actor,
        method: &str,
        params: Value,
    ) -> Result<Value, rpc::RpcError> {
        self.pads.call(&ctx(actor), method, params).await
    }

    async fn make(&self, name: &str) {
        self.call(
            Actor::user(),
            "pad.create",
            json!({"name": name, "text": "x"}),
        )
        .await
        .unwrap();
    }

    fn pass(&self, days: i64) {
        self.now.fetch_add(days * DAY, Ordering::SeqCst);
    }

    fn sweep(&self) -> Vec<String> {
        self.pads.expire(&ctx(Actor::user())).unwrap()
    }

    async fn exists(&self, name: &str) -> bool {
        self.call(
            Actor::user(),
            "pad.read",
            json!({"name": name, "touch": false}),
        )
        .await
        .is_ok()
    }

    async fn gone(&self, name: &str) {
        for _ in 0..100 {
            if !self.exists(name).await {
                return;
            }
            tokio::task::yield_now().await;
        }
        assert!(!self.exists(name).await, "{name} stayed");
    }

    async fn clears(&self) -> Vec<SettleClear> {
        let value = self
            .call(Actor::user(), "pad.cleared", Value::Null)
            .await
            .unwrap();
        serde_json::from_value(value).unwrap()
    }
}

#[tokio::test]
async fn pa12_a_root_pad_with_no_need_keep_or_user_read_for_14_days_leaves_with_cause_expired() {
    let w = world();
    w.make("old").await;
    let incarnation: i64 = w
        .call(
            Actor::user(),
            "pad.read",
            json!({"name": "old", "touch": false}),
        )
        .await
        .unwrap()["incarnation"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap();
    w.pass(14);
    w.now.fetch_sub(1, Ordering::SeqCst);
    assert!(w.sweep().is_empty());
    w.now.fetch_add(1, Ordering::SeqCst);

    assert_eq!(w.sweep(), ["old"]);

    assert!(!w.exists("old").await);
    let db = storage::connect(w.dir.path()).unwrap();
    assert_eq!(
        pads::source_state(&db, incarnation).unwrap(),
        pads::PadSourceState::Deleted(pads::PadDeletion::Expired)
    );
    assert!(w.sweep().is_empty());
}

#[tokio::test]
async fn pa12_one_user_read_on_day_13_keeps_it() {
    let w = world();
    w.make("read").await;
    w.make("unread").await;
    w.pass(13);
    w.call(Actor::user(), "pad.read", json!({"name": "read"}))
        .await
        .unwrap();
    w.pass(1);

    assert_eq!(w.sweep(), ["unread"]);
    w.pass(13);
    assert_eq!(w.sweep(), ["read"]);
}

#[tokio::test]
async fn pa12_an_agent_read_a_touch_false_read_a_need_a_keep_or_a_home_keeps_it() {
    let w = world();
    for name in ["agent-read", "no-touch", "needed", "kept", "homed", "plain"] {
        w.make(name).await;
    }
    w.call(
        Actor::user(),
        "pad.keep",
        json!({"name": "kept", "kept": true}),
    )
    .await
    .unwrap();
    w.call(
        Actor::user(),
        "pad.need",
        json!({"name": "needed", "kind": "read", "why": "look"}),
    )
    .await
    .unwrap();
    w.pads
        .set_home(&ctx(Actor::user()), "homed", Some("1".into()))
        .await
        .unwrap();
    w.pass(10);
    w.call(agent(), "pad.read", json!({"name": "agent-read"}))
        .await
        .unwrap();
    w.call(
        Actor::user(),
        "pad.read",
        json!({"name": "no-touch", "touch": false}),
    )
    .await
    .unwrap();
    w.pass(4);

    assert_eq!(w.sweep(), ["agent-read", "no-touch", "plain"]);
    assert!(w.exists("needed").await && w.exists("kept").await && w.exists("homed").await);
}

#[tokio::test]
async fn pa12_every_pad_due_in_one_check_leaves_in_one_operation() {
    let w = world();
    for name in ["a", "b", "c"] {
        w.make(name).await;
    }
    w.pass(14);

    assert_eq!(w.sweep().len(), 3);

    let clears = w.clears().await;
    assert_eq!(clears.len(), 1);
    assert_eq!(clears[0].workstream, None);
    assert_eq!(clears[0].pads.len(), 3);
    for pad in &clears[0].pads {
        w.call(
            Actor::user(),
            "pad.restore",
            json!({"project": clears[0].project, "operation": pad.operation}),
        )
        .await
        .unwrap();
    }
    assert!(w.exists("a").await && w.exists("b").await && w.exists("c").await);
}

#[tokio::test(start_paused = true)]
async fn pa12_the_sweep_runs_at_start_and_every_hour() {
    let w = world();
    w.make("first").await;
    w.pass(14);
    w.pads
        .start_expiry(ctx(Actor::user()), std::time::Duration::from_secs(3600));
    w.gone("first").await;

    w.make("second").await;
    w.pass(14);
    tokio::time::advance(std::time::Duration::from_secs(3600)).await;
    w.gone("second").await;
}
