#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use contracts::{Actor, ActorKind};
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};

const DAY: i64 = 86_400_000;

struct World {
    dir: tempfile::TempDir,
    pads: Arc<Pads>,
    now: Arc<AtomicI64>,
}

fn ctx(actor: Actor) -> Ctx {
    Ctx {
        actor,
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    }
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
    async fn call(&self, method: &str, params: Value) -> Value {
        self.pads
            .call(&ctx(Actor::user()), method, params)
            .await
            .unwrap()
    }

    async fn make(&self, name: &str, home: Option<&str>) -> Value {
        let pad = self
            .call("pad.create", json!({"name":name,"text":"secret"}))
            .await;
        if let Some(home) = home {
            self.call("pad.move", json!({"name":name,"home":home}))
                .await;
        }
        pad
    }

    async fn archived(&self) -> Vec<Value> {
        self.call("pad.archived", Value::Null)
            .await
            .as_array()
            .unwrap()
            .clone()
    }

    fn rows(&self, sql: &str) -> Vec<String> {
        let db = storage::connect(self.dir.path()).unwrap();
        let mut stmt = db.prepare(sql).unwrap();
        stmt.query_map([], |r| r.get(0))
            .unwrap()
            .map(Result::unwrap)
            .collect()
    }
}

fn id(row: &Value) -> Value {
    json!({"project":row["project"],"operation":row["operation"]})
}

#[tokio::test]
async fn pa29_archived_lists_every_retained_pad_newest_first() {
    let w = world();
    let agent = Actor {
        kind: ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    };
    for name in ["user", "agent", "settled", "expired", "plain"] {
        w.make(name, (name == "settled").then_some("w1")).await;
        w.now.fetch_add(1, Ordering::SeqCst);
    }
    w.pads
        .call(
            &ctx(agent),
            "pad.delete",
            json!({"name":"agent","operation":"k-agent"}),
        )
        .await
        .unwrap();
    w.call("pad.delete", json!({"name":"user","operation":"k-user"}))
        .await;
    w.pads.settle(&ctx(Actor::user()), "w1", 1, &[]).unwrap();
    w.now.fetch_add(14 * DAY, Ordering::SeqCst);
    w.make("fresh", None).await;
    assert_eq!(w.pads.expire(&ctx(Actor::user())).unwrap().len(), 2);
    w.call("pad.delete", json!({"name":"fresh","operation":"k-fresh"}))
        .await;
    {
        let db = storage::connect(w.dir.path()).unwrap();
        db.execute(
            "UPDATE pad_deletions SET operation='old-build' WHERE operation='client:k-user'",
            [],
        )
        .unwrap();
    }

    let rows = w.archived().await;
    let names: Vec<_> = rows.iter().map(|r| r["name"].as_str().unwrap()).collect();
    assert_eq!(names.len(), 6);
    assert_eq!(names[0], "fresh");
    let stamps: Vec<_> = rows
        .iter()
        .map(|r| r["updated_at"].as_i64().unwrap())
        .collect();
    assert!(stamps.windows(2).all(|p| p[0] >= p[1]), "{stamps:?}");
    let settled = rows.iter().find(|r| r["name"] == "settled").unwrap();
    assert_eq!(settled["home"], "w1");
    assert!(settled["home_name"].is_null());
    let old = rows.iter().find(|r| r["name"] == "user").unwrap();
    assert_eq!(old["operation"], "old-build");
    for row in &rows {
        assert!(row["incarnation"].is_string() && row["project"].is_string());
        w.call("pad.restore", id(row)).await;
    }
    assert!(w.archived().await.is_empty());
}

#[tokio::test]
async fn pa29_archived_lists_a_pad_once_by_its_latest_deletion_and_not_a_restored_one() {
    let w = world();
    w.make("again", None).await;
    w.make("back", None).await;
    for operation in ["first", "second"] {
        w.call("pad.delete", json!({"name":"again","operation":operation}))
            .await;
        let rows = w.archived().await;
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0]["operation"], operation);
        if operation == "first" {
            w.call("pad.restore", id(&rows[0])).await;
        }
    }
    w.call("pad.delete", json!({"name":"back","operation":"gone"}))
        .await;
    let back = w
        .archived()
        .await
        .into_iter()
        .find(|r| r["name"] == "back")
        .unwrap();
    w.call("pad.restore", id(&back)).await;
    let names: Vec<_> = w
        .archived()
        .await
        .iter()
        .map(|r| r["name"].clone())
        .collect();
    assert_eq!(names, [json!("again")]);
}

#[tokio::test]
async fn pa29_archived_carries_no_text_and_changes_nothing() {
    let w = world();
    w.make("notes", Some("w1")).await;
    w.call("pad.delete", json!({"name":"notes","operation":"k"}))
        .await;
    let before = (
        w.rows("SELECT operation||restored FROM pad_deletions"),
        w.rows("SELECT name FROM pads"),
    );
    let rows = w.archived().await;
    assert!(!serde_json::to_string(&rows).unwrap().contains("secret"));
    assert!(rows[0].get("text").is_none());
    assert_eq!(
        before,
        (
            w.rows("SELECT operation||restored FROM pad_deletions"),
            w.rows("SELECT name FROM pads")
        )
    );
}

#[tokio::test]
async fn pa30_a_settle_cleared_pad_restores() {
    let w = world();
    let pad = w.make("audit", Some("w1")).await;
    w.pads.settle(&ctx(Actor::user()), "w1", 1, &[]).unwrap();
    let row = w.archived().await.remove(0);
    let restored = w.call("pad.restore", id(&row)).await;
    assert_eq!(restored["pad"]["incarnation"], pad["incarnation"]);
    assert_eq!(restored["pad"]["text"], "secret");
    assert_eq!(
        w.call("pad.read", json!({"name":"audit"})).await["revision"],
        pad["revision"]
    );
}

#[tokio::test]
async fn pa30_an_expired_pad_restores() {
    let w = world();
    let pad = w.make("old", None).await;
    w.now.fetch_add(15 * DAY, Ordering::SeqCst);
    assert_eq!(w.pads.expire(&ctx(Actor::user())).unwrap(), ["old"]);
    let row = w.archived().await.remove(0);
    let restored = w.call("pad.restore", id(&row)).await;
    assert_eq!(restored["pad"]["incarnation"], pad["incarnation"]);
    assert_eq!(
        w.call("pad.read", json!({"name":"old"})).await["text"],
        "secret"
    );
}

#[tokio::test]
async fn pa31_a_restored_pad_survives_the_hourly_check() {
    let w = world();
    w.make("old", None).await;
    w.now.fetch_add(15 * DAY, Ordering::SeqCst);
    assert_eq!(w.pads.expire(&ctx(Actor::user())).unwrap(), ["old"]);
    let row = w.archived().await.remove(0);
    w.call("pad.restore", id(&row)).await;

    assert!(w.pads.expire(&ctx(Actor::user())).unwrap().is_empty());
    w.now.fetch_add(3_600_000, Ordering::SeqCst);
    assert!(w.pads.expire(&ctx(Actor::user())).unwrap().is_empty());
    assert_eq!(
        w.call("pad.read", json!({"name":"old","touch":false}))
            .await["name"],
        "old"
    );
    assert!(w.archived().await.is_empty());
}
