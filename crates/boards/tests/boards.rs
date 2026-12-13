#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::panic, clippy::indexing_slicing)]

use boards::{Boards, PRESENCE_TTL_MS};
use contracts::{Actor, ActorKind, EventData};
use provenance::Touches;
use rpc::{Bus, Ctx, Module, code};
use serde_json::{Value, json};
use std::sync::Arc;
use std::sync::atomic::{AtomicI64, Ordering};
use tempfile::TempDir;

fn agent(id: &str) -> Actor {
    Actor {
        kind: ActorKind::Agent,
        id: id.into(),
        parent: None,
    }
}

fn shape(id: &str, x: f64, y: f64) -> Value {
    json!({
        "id": id,
        "kind": "dot",
        "owner": {"kind": "agent", "id": "forged", "parent": null},
        "x": x,
        "y": y,
        "geometry": {"r": 4},
        "text": "note",
        "created_at": 0,
    })
}

struct Rig {
    boards: Boards,
    bus: Bus,
    touches: Arc<Touches>,
    dir: TempDir,
    clock: Arc<AtomicI64>,
}

impl Rig {
    fn new() -> Self {
        let dir = TempDir::new().unwrap();
        let bus = Bus::new();
        let clock = Arc::new(AtomicI64::new(1_000));
        let boards = Boards::open(dir.path(), bus.clone()).unwrap().with_clock({
            let clock = Arc::clone(&clock);
            move || clock.load(Ordering::SeqCst)
        });
        Self {
            boards,
            bus,
            touches: Arc::new(Touches::in_memory().unwrap()),
            dir,
            clock,
        }
    }

    async fn call(
        &self,
        actor: &Actor,
        method: &str,
        params: Value,
    ) -> Result<Value, rpc::RpcError> {
        let ctx = Ctx {
            actor: actor.clone(),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        self.boards.call(&ctx, method, params).await
    }

    async fn ok(&self, actor: &Actor, method: &str, params: Value) -> Value {
        self.call(actor, method, params).await.unwrap()
    }

    async fn fail(&self, actor: &Actor, method: &str, params: Value) -> rpc::RpcError {
        self.call(actor, method, params).await.unwrap_err()
    }

    async fn add(&self, actor: &Actor, shape: Value) -> Value {
        let revision = self.read(actor, "r1").await["revision"].as_u64().unwrap();
        self.ok(
            actor,
            "board.edit",
            json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "add", "shape": shape}]}),
        )
        .await
    }

    async fn read(&self, actor: &Actor, home: &str) -> Value {
        self.ok(actor, "board.read", json!({"home": home})).await
    }

    async fn shape_of(&self, actor: &Actor, home: &str, id: &str) -> Value {
        let board = self.read(actor, home).await;
        board["shapes"]
            .as_array()
            .unwrap()
            .iter()
            .find(|shape| shape["id"] == id)
            .unwrap()
            .clone()
    }
}

async fn heart(rig: &Rig, actor: &Actor, holding: Value, acting: Value) {
    rig.ok(
        actor,
        "board.presence",
        json!({"home": "r1", "holding": holding, "acting": acting}),
    )
    .await;
}

async fn revision(rig: &Rig, actor: &Actor) -> u64 {
    rig.read(actor, "r1").await["revision"].as_u64().unwrap()
}

#[tokio::test]
async fn bd1_a_fresh_board_reads_empty_at_revision_one() {
    let rig = Rig::new();
    let board = rig.read(&Actor::user(), "r1").await;
    assert_eq!(board["shapes"], json!([]));
    assert_eq!(board["revision"], 1);
}

#[tokio::test]
async fn bd1_add_stamps_the_maker_and_keeps_the_shape() {
    let rig = Rig::new();
    let maker = agent("a");
    let mut events = rig.bus.subscribe();

    let edited = rig.add(&maker, shape("s1", 10.0, 20.0)).await;
    assert_eq!(edited["revision"], 2);

    let EventData::BoardChanged { home } = events.try_recv().unwrap().data else {
        panic!("expected board.changed");
    };
    assert_eq!(home, "r1");
    assert!(events.try_recv().is_err());

    let shape = rig.shape_of(&maker, "r1", "s1").await;
    assert_eq!(shape["kind"], "dot");
    assert_eq!(
        shape["owner"],
        json!({"kind": "agent", "id": "a", "parent": null})
    );
    assert_eq!(shape["x"], 10.0);
    assert_eq!(shape["y"], 20.0);
    assert_eq!(shape["geometry"], json!({"r": 4}));
    assert_eq!(shape["text"], "note");
    assert_eq!(shape["created_at"], json!(1_000));
    assert_eq!(shape["locked_by"], Value::Null);
    assert_eq!(
        rig.touches.history("board:r1").unwrap().len(),
        1,
        "the edit logs a wrote Touch"
    );
}

#[tokio::test]
async fn bd1_a_duplicate_shape_id_conflicts_and_leaves_no_trace() {
    let rig = Rig::new();
    rig.add(&agent("a"), shape("s1", 10.0, 20.0)).await;
    let board = rig.read(&Actor::user(), "r1").await;
    let touches = rig.touches.history("board:r1").unwrap().len();
    let mut events = rig.bus.subscribe();

    let refused = rig
        .fail(
            &agent("b"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [{"op": "add", "shape": shape("s1", 99.0, 99.0)}]}),
        )
        .await;
    assert_eq!(refused.code, code::CONFLICT);

    assert_eq!(rig.read(&Actor::user(), "r1").await, board);
    assert!(events.try_recv().is_err());
    assert_eq!(rig.touches.history("board:r1").unwrap().len(), touches);
}

#[tokio::test]
async fn bd1_move_changes_the_position_and_delete_removes_the_shape() {
    let rig = Rig::new();
    rig.add(&agent("a"), shape("s1", 10.0, 20.0)).await;
    let revision = rig.read(&agent("a"), "r1").await["revision"]
        .as_u64()
        .unwrap();

    let edited = rig
        .ok(
            &Actor::user(),
            "board.edit",
            json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "move", "id": "s1", "x": 30.0, "y": 40.0}]}),
        )
        .await;
    assert_eq!(edited["revision"], revision + 1);
    let moved = rig.shape_of(&agent("a"), "r1", "s1").await;
    assert_eq!(moved["x"], 30.0);
    assert_eq!(moved["y"], 40.0);

    let revision = edited["revision"].as_u64().unwrap();
    rig.ok(
        &agent("a"),
        "board.edit",
        json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "delete", "id": "s1"}]}),
    )
    .await;
    assert_eq!(rig.read(&agent("a"), "r1").await["shapes"], json!([]));

    for op in [
        json!({"op": "move", "id": "ghost", "x": 1.0, "y": 1.0}),
        json!({"op": "delete", "id": "ghost"}),
        json!({"op": "lock", "id": "ghost"}),
        json!({"op": "unlock", "id": "ghost"}),
    ] {
        let revision = rig.read(&agent("a"), "r1").await["revision"]
            .as_u64()
            .unwrap();
        let refused = rig
            .fail(
                &agent("a"),
                "board.edit",
                json!({"home": "r1", "expectedRevision": revision, "ops": [op]}),
            )
            .await;
        assert_eq!(refused.code, code::NOT_FOUND, "{op}");
    }
}

#[tokio::test]
async fn bd1_an_edit_that_changes_nothing_leaves_the_revision() {
    let rig = Rig::new();
    rig.add(&agent("a"), shape("s1", 10.0, 20.0)).await;
    let board = rig.read(&agent("a"), "r1").await;
    let touches = rig.touches.history("board:r1").unwrap().len();
    let mut events = rig.bus.subscribe();

    let edited = rig
        .ok(
            &agent("a"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [
                {"op": "move", "id": "s1", "x": 10.0, "y": 20.0},
                {"op": "unlock", "id": "s1"},
            ]}),
        )
        .await;
    assert_eq!(edited["revision"], board["revision"]);
    assert!(events.try_recv().is_err());
    assert_eq!(rig.touches.history("board:r1").unwrap().len(), touches);
    assert_eq!(rig.read(&agent("a"), "r1").await, board);
}

#[tokio::test]
async fn bd1_lock_and_unlock_keep_the_persisted_lock() {
    let rig = Rig::new();
    rig.add(&agent("a"), shape("s1", 10.0, 20.0)).await;
    let a = agent("a");
    let b = agent("b");

    let stamped = revision(&rig, &a).await;
    rig.ok(
        &a,
        "board.edit",
        json!({"home": "r1", "expectedRevision": stamped, "ops": [{"op": "lock", "id": "s1"}]}),
    )
    .await;
    let locked = rig.shape_of(&a, "r1", "s1").await;
    assert_eq!(
        locked["locked_by"],
        json!({"kind": "agent", "id": "a", "parent": null})
    );
    assert_eq!(locked["locked_at"], json!(1_000));

    let stamped = revision(&rig, &a).await;
    let refused = rig
        .fail(
            &b,
            "board.edit",
            json!({"home": "r1", "expectedRevision": stamped, "ops": [{"op": "unlock", "id": "s1"}]}),
        )
        .await;
    assert_eq!(refused.code, code::FORBIDDEN);
    let refused = rig
        .fail(
            &b,
            "board.edit",
            json!({"home": "r1", "expectedRevision": stamped, "ops": [{"op": "lock", "id": "s1"}]}),
        )
        .await;
    assert_eq!(refused.code, code::FORBIDDEN);
    assert_eq!(
        rig.shape_of(&a, "r1", "s1").await["locked_by"]["id"],
        json!("a"),
        "a refused op keeps the lock"
    );

    let stamped = revision(&rig, &a).await;
    rig.ok(
        &a,
        "board.edit",
        json!({"home": "r1", "expectedRevision": stamped, "ops": [{"op": "unlock", "id": "s1"}]}),
    )
    .await;
    let unlocked = rig.shape_of(&a, "r1", "s1").await;
    assert_eq!(unlocked["locked_by"], Value::Null);
    assert_eq!(unlocked["locked_at"], Value::Null);
}

#[tokio::test]
async fn bd1_another_actors_kept_lock_refuses_move_and_delete() {
    let rig = Rig::new();
    rig.add(&agent("a"), shape("s1", 10.0, 20.0)).await;
    let a = agent("a");
    let b = agent("b");
    let revision = rig.read(&a, "r1").await["revision"].as_u64().unwrap();
    rig.ok(
        &a,
        "board.edit",
        json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "lock", "id": "s1"}]}),
    )
    .await;

    for op in [
        json!({"op": "move", "id": "s1", "x": 99.0, "y": 99.0}),
        json!({"op": "delete", "id": "s1"}),
    ] {
        let revision = rig.read(&a, "r1").await["revision"].as_u64().unwrap();
        let refused = rig
            .fail(
                &b,
                "board.edit",
                json!({"home": "r1", "expectedRevision": revision, "ops": [op]}),
            )
            .await;
        assert_eq!(refused.code, code::FORBIDDEN, "{op}");
        let shape = rig.shape_of(&a, "r1", "s1").await;
        assert_eq!(shape["x"], 10.0, "{op}");
    }

    let revision = rig.read(&a, "r1").await["revision"].as_u64().unwrap();
    rig.ok(
        &a,
        "board.edit",
        json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "move", "id": "s1", "x": 50.0, "y": 50.0}]}),
    )
    .await;
    assert_eq!(rig.shape_of(&a, "r1", "s1").await["x"], 50.0);
}

#[tokio::test]
async fn bd1_a_stale_expected_revision_conflicts_and_two_writers_have_one_winner() {
    let rig = Rig::new();
    let board = rig.read(&agent("a"), "r1").await;
    let stale = rig
        .fail(
            &agent("a"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": 7, "ops": [{"op": "add", "shape": shape("s1", 0.0, 0.0)}]}),
        )
        .await;
    assert_eq!(stale.code, code::CONFLICT);
    assert!(
        stale.message.contains("the Board is at Revision 1"),
        "{stale}"
    );
    assert_eq!(rig.read(&agent("a"), "r1").await, board);

    let first = rig
        .call(
            &agent("a"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [{"op": "add", "shape": shape("s1", 0.0, 0.0)}]}),
        )
        .await;
    let second = rig
        .call(
            &agent("b"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [{"op": "add", "shape": shape("s2", 1.0, 1.0)}]}),
        )
        .await;
    assert!(first.is_ok(), "{first:?}");
    assert_eq!(second.unwrap_err().code, code::CONFLICT);
    let board = rig.read(&agent("a"), "r1").await;
    assert_eq!(board["shapes"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn bd1_shapes_survive_reopen() {
    let rig = Rig::new();
    rig.add(&agent("a"), shape("s1", 10.0, 20.0)).await;
    let revision = rig.read(&agent("a"), "r1").await["revision"]
        .as_u64()
        .unwrap();
    rig.ok(
        &agent("a"),
        "board.edit",
        json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "lock", "id": "s1"}]}),
    )
    .await;

    let Rig {
        dir, bus, clock, ..
    } = rig;
    let reopened = Boards::open(dir.path(), bus.clone())
        .unwrap()
        .with_clock(move || clock.load(Ordering::SeqCst));
    let ctx = Ctx {
        actor: Actor::user(),
        bus,
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let board = reopened
        .call(&ctx, "board.read", json!({"home": "r1"}))
        .await
        .unwrap();
    assert_eq!(board["revision"], 3);
    let shape = &board["shapes"].as_array().unwrap()[0];
    assert_eq!(shape["id"], "s1");
    assert_eq!(shape["locked_by"]["id"], json!("a"));
    assert_eq!(shape["kind"], "dot");
}

#[tokio::test]
async fn oc8734a_a_write_moves_the_revision_and_a_read_does_not() {
    let rig = Rig::new();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let start = rig.boards.revision().unwrap();
    rig.boards
        .call(&ctx, "board.read", json!({"home": "r1"}))
        .await
        .unwrap();
    assert_eq!(rig.boards.revision(), Some(start));
    rig.boards
        .call(
            &ctx,
            "board.edit",
            json!({"home": "r1", "expectedRevision": 1, "ops": [{"op": "add", "shape": shape("s1", 0.0, 0.0)}]}),
        )
        .await
        .unwrap();
    let written = rig.boards.revision().unwrap();
    assert_ne!(written, start);
    rig.boards
        .call(&ctx, "board.read", json!({"home": "r1"}))
        .await
        .unwrap();
    assert_eq!(rig.boards.revision(), Some(written));
}

#[tokio::test]
async fn bd2_presence_keeps_what_a_gesture_holds_until_the_ttl() {
    let rig = Rig::new();

    heart(&rig, &Actor::user(), json!(["s1"]), json!("drawing")).await;
    heart(&rig, &agent("a"), json!(["s2", "s3"]), json!("polishing")).await;
    let entries = rig.boards.presence_of("r1");
    assert_eq!(entries.len(), 2, "{entries:?}");
    let user = entries
        .iter()
        .find(|e| e.actor.kind == ActorKind::User)
        .unwrap();
    assert_eq!(user.holding, ["s1"]);
    assert_eq!(user.acting.as_deref(), Some("drawing"));

    heart(&rig, &Actor::user(), json!(["s9"]), Value::Null).await;
    let user = rig
        .boards
        .presence_of("r1")
        .into_iter()
        .find(|e| e.actor.kind == ActorKind::User)
        .unwrap();
    assert_eq!(user.holding, ["s9"]);
    assert_eq!(user.acting, None);
    assert_eq!(rig.boards.presence_of("r1").len(), 2);

    rig.clock
        .store(1_000 + PRESENCE_TTL_MS + PRESENCE_TTL_MS, Ordering::SeqCst);
    assert!(rig.boards.presence_of("r1").is_empty());
    assert!(rig.boards.presence_of("r2").is_empty());
}

#[tokio::test]
async fn bd2_presence_is_never_stored() {
    let rig = Rig::new();
    rig.ok(
        &Actor::user(),
        "board.presence",
        json!({"home": "r1", "holding": ["s1"], "acting": null}),
    )
    .await;
    assert_eq!(rig.boards.presence_of("r1").len(), 1);

    let Rig { dir, bus, .. } = rig;
    let reopened = Boards::open(dir.path(), bus).unwrap();
    assert!(reopened.presence_of("r1").is_empty());
}
