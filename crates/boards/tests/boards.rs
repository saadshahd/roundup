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

fn element(id: &str, x: f64, y: f64) -> Value {
    json!({"id": id, "type": "ellipse", "x": x, "y": y, "width": 8.0, "height": 8.0, "strokeColor": "#fc6a3e"})
}

fn item(id: &str, x: f64, y: f64) -> Value {
    json!({
        "id": id,
        "owner": {"kind": "agent", "id": "forged", "parent": null},
        "element": element(id, x, y),
        "created_at": 0,
    })
}

fn update(id: &str, x: f64, y: f64) -> Value {
    json!({"op": "update", "id": id, "element": element(id, x, y)})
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

    async fn add(&self, actor: &Actor, item: Value) -> Value {
        let revision = self.read(actor, "r1").await["revision"].as_u64().unwrap();
        self.ok(
            actor,
            "board.edit",
            json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "add", "item": item}]}),
        )
        .await
    }

    async fn read(&self, actor: &Actor, home: &str) -> Value {
        self.ok(actor, "board.read", json!({"home": home})).await
    }

    async fn item_of(&self, actor: &Actor, home: &str, id: &str) -> Value {
        let board = self.read(actor, home).await;
        board["items"]
            .as_array()
            .unwrap()
            .iter()
            .find(|item| item["id"] == id)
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
    assert_eq!(board["items"], json!([]));
    assert_eq!(board["revision"], 1);
}

#[tokio::test]
async fn bd1_add_stamps_the_maker_and_keeps_the_item() {
    let rig = Rig::new();
    let maker = agent("a");
    let mut events = rig.bus.subscribe();

    let edited = rig.add(&maker, item("s1", 10.0, 20.0)).await;
    assert_eq!(edited["revision"], 2);

    let EventData::BoardChanged { home } = events.try_recv().unwrap().data else {
        panic!("expected board.changed");
    };
    assert_eq!(home, "r1");
    assert!(events.try_recv().is_err());

    let item = rig.item_of(&maker, "r1", "s1").await;
    assert_eq!(
        item["owner"],
        json!({"kind": "agent", "id": "a", "parent": null})
    );
    assert_eq!(item["element"], element("s1", 10.0, 20.0));
    assert_eq!(item["created_at"], json!(1_000));
    assert_eq!(item["locked_by"], Value::Null);
    assert_eq!(
        rig.touches.history("board:r1").unwrap().len(),
        1,
        "the edit logs a wrote Touch"
    );
}

#[tokio::test]
async fn bd1_a_duplicate_item_id_conflicts_and_leaves_no_trace() {
    let rig = Rig::new();
    rig.add(&agent("a"), item("s1", 10.0, 20.0)).await;
    let board = rig.read(&Actor::user(), "r1").await;
    let touches = rig.touches.history("board:r1").unwrap().len();
    let mut events = rig.bus.subscribe();

    let refused = rig
        .fail(
            &agent("b"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [{"op": "add", "item": item("s1", 99.0, 99.0)}]}),
        )
        .await;
    assert_eq!(refused.code, code::CONFLICT);

    assert_eq!(rig.read(&Actor::user(), "r1").await, board);
    assert!(events.try_recv().is_err());
    assert_eq!(rig.touches.history("board:r1").unwrap().len(), touches);
}

#[tokio::test]
async fn bd1_update_replaces_the_element_and_delete_removes_the_item() {
    let rig = Rig::new();
    rig.add(&agent("a"), item("s1", 10.0, 20.0)).await;
    let revision = rig.read(&agent("a"), "r1").await["revision"]
        .as_u64()
        .unwrap();

    let edited = rig
        .ok(
            &Actor::user(),
            "board.edit",
            json!({"home": "r1", "expectedRevision": revision, "ops": [update("s1", 30.0, 40.0)]}),
        )
        .await;
    assert_eq!(edited["revision"], revision + 1);
    let moved = rig.item_of(&agent("a"), "r1", "s1").await;
    assert_eq!(moved["element"], element("s1", 30.0, 40.0));

    let revision = edited["revision"].as_u64().unwrap();
    rig.ok(
        &agent("a"),
        "board.edit",
        json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "delete", "id": "s1"}]}),
    )
    .await;
    assert_eq!(rig.read(&agent("a"), "r1").await["items"], json!([]));

    for op in [
        update("ghost", 1.0, 1.0),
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
    rig.add(&agent("a"), item("s1", 10.0, 20.0)).await;
    let board = rig.read(&agent("a"), "r1").await;
    let touches = rig.touches.history("board:r1").unwrap().len();
    let mut events = rig.bus.subscribe();

    let edited = rig
        .ok(
            &agent("a"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [
                update("s1", 10.0, 20.0),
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
    rig.add(&agent("a"), item("s1", 10.0, 20.0)).await;
    let a = agent("a");
    let b = agent("b");

    let stamped = revision(&rig, &a).await;
    rig.ok(
        &a,
        "board.edit",
        json!({"home": "r1", "expectedRevision": stamped, "ops": [{"op": "lock", "id": "s1"}]}),
    )
    .await;
    let locked = rig.item_of(&a, "r1", "s1").await;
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
        rig.item_of(&a, "r1", "s1").await["locked_by"]["id"],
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
    let unlocked = rig.item_of(&a, "r1", "s1").await;
    assert_eq!(unlocked["locked_by"], Value::Null);
    assert_eq!(unlocked["locked_at"], Value::Null);
}

#[tokio::test]
async fn bd1_another_actors_kept_lock_refuses_move_and_delete() {
    let rig = Rig::new();
    rig.add(&agent("a"), item("s1", 10.0, 20.0)).await;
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
        update("s1", 99.0, 99.0),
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
        let item = rig.item_of(&a, "r1", "s1").await;
        assert_eq!(item["element"]["x"], 10.0, "{op}");
    }

    let revision = rig.read(&a, "r1").await["revision"].as_u64().unwrap();
    rig.ok(
        &a,
        "board.edit",
        json!({"home": "r1", "expectedRevision": revision, "ops": [update("s1", 50.0, 50.0)]}),
    )
    .await;
    assert_eq!(rig.item_of(&a, "r1", "s1").await["element"]["x"], 50.0);
}

#[tokio::test]
async fn bd1_a_stale_expected_revision_conflicts_and_two_writers_have_one_winner() {
    let rig = Rig::new();
    let board = rig.read(&agent("a"), "r1").await;
    let stale = rig
        .fail(
            &agent("a"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": 7, "ops": [{"op": "add", "item": item("s1", 0.0, 0.0)}]}),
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
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [{"op": "add", "item": item("s1", 0.0, 0.0)}]}),
        )
        .await;
    let second = rig
        .call(
            &agent("b"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": board["revision"], "ops": [{"op": "add", "item": item("s2", 1.0, 1.0)}]}),
        )
        .await;
    assert!(first.is_ok(), "{first:?}");
    assert_eq!(second.unwrap_err().code, code::CONFLICT);
    let board = rig.read(&agent("a"), "r1").await;
    assert_eq!(board["items"].as_array().unwrap().len(), 1);
}

#[tokio::test]
async fn bd1_items_survive_reopen() {
    let rig = Rig::new();
    rig.add(&agent("a"), item("s1", 10.0, 20.0)).await;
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
    let item = &board["items"].as_array().unwrap()[0];
    assert_eq!(item["id"], "s1");
    assert_eq!(item["locked_by"]["id"], json!("a"));
    assert_eq!(item["element"], element("s1", 10.0, 20.0));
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
            json!({"home": "r1", "expectedRevision": 1, "ops": [{"op": "add", "item": item("s1", 0.0, 0.0)}]}),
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

impl Rig {
    fn reopened(self) -> Self {
        let Rig {
            dir,
            bus,
            touches,
            clock,
            ..
        } = self;
        let boards = Boards::open(dir.path(), bus.clone()).unwrap().with_clock({
            let clock = Arc::clone(&clock);
            move || clock.load(Ordering::SeqCst)
        });
        Self {
            boards,
            bus,
            touches,
            dir,
            clock,
        }
    }

    async fn library(&self) -> Vec<Value> {
        self.ok(&agent("a"), "board.library", json!({})).await["items"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn library_items(&self) -> Vec<Value> {
        self.ok(&Actor::user(), "board.readLibrary", Value::Null)
            .await["libraryItems"]
            .as_array()
            .unwrap()
            .clone()
    }

    async fn save_library(&self, items: Vec<Value>) {
        self.ok(
            &Actor::user(),
            "board.saveLibrary",
            json!({"libraryItems": items}),
        )
        .await;
    }

    async fn place(
        &self,
        actor: &Actor,
        expected: u64,
        item: &str,
        x: f64,
        y: f64,
    ) -> Result<Value, rpc::RpcError> {
        self.call(
            actor,
            "board.edit",
            json!({"home": "r1", "expectedRevision": expected, "ops": [{"op": "place", "item": item, "x": x, "y": y}]}),
        )
        .await
    }
}

fn library_item(id: &str, name: Option<&str>) -> Value {
    let mut item = json!({
        "id": id,
        "status": "unpublished",
        "created": 1,
        "elements": [
            {"id": "box", "type": "rectangle", "x": 100.0, "y": 50.0, "width": 40.0, "height": 20.0, "groupIds": ["g"], "boundElements": [{"id": "label", "type": "text"}]},
            {"id": "label", "type": "text", "x": 110.0, "y": 55.0, "width": 20.0, "height": 10.0, "text": "go", "groupIds": ["g"], "containerId": "box"},
            {"id": "tail", "type": "arrow", "x": 140.0, "y": 60.0, "width": 30.0, "height": 15.0, "points": [[0.0, 0.0], [30.0, -10.0], [10.0, 5.0]], "groupIds": ["g"], "startBinding": {"elementId": "box", "focus": 0, "gap": 1}},
            {"id": "gone", "type": "rectangle", "x": 0.0, "y": 0.0, "width": 5.0, "height": 5.0, "isDeleted": true},
        ],
    });
    if let Some(name) = name {
        item["name"] = json!(name);
    }
    item
}

fn ids_of(items: &[Value]) -> Vec<String> {
    items
        .iter()
        .map(|item| item["id"].as_str().unwrap().to_owned())
        .collect()
}

#[tokio::test]
async fn sb9_a_library_item_survives_close_and_daemon_restart() {
    let rig = Rig::new();
    let mut items = rig.library_items().await;
    items.push(library_item("mine", Some("Mine")));
    items[0]["name"] = json!("Renamed");
    let removed = items.remove(1)["id"].as_str().unwrap().to_owned();
    rig.save_library(items.clone()).await;

    let rig = rig.reopened();
    assert_eq!(rig.library_items().await, items);
    let listed = rig.library().await;
    assert_eq!(listed[0]["name"], "Renamed");
    assert!(
        listed
            .iter()
            .any(|item| item["id"] == "mine" && item["name"] == "Mine")
    );
    assert!(!ids_of(&listed).contains(&removed));
}

#[tokio::test]
async fn sb9_first_run_starts_from_the_bundled_library() {
    let rig = Rig::new();
    let listed = rig.library().await;
    assert_eq!(listed.len(), 116);
    let ids = ids_of(&listed);
    for set in [
        "awesome-icons",
        "decision-flow-control",
        "drwnio",
        "forms",
        "software-architecture",
        "system-design",
    ] {
        assert!(ids.contains(&format!("{set}-1")), "{set}: {ids:?}");
    }
    let unique: std::collections::HashSet<&String> = ids.iter().collect();
    assert_eq!(unique.len(), 116, "ids repeat: {ids:?}");
    assert_eq!(ids_of(&rig.library().await), ids, "ids hold between reads");
    assert!(rig.library_items().await.iter().all(|item| {
        item["elements"]
            .as_array()
            .is_some_and(|elements| !elements.is_empty())
    }));
}

#[tokio::test]
async fn sb9_an_app_update_keeps_the_users_library() {
    let rig = Rig::new();
    let mut items = rig.library_items().await;
    let removed = items.remove(0)["id"].as_str().unwrap().to_owned();
    rig.save_library(items).await;

    let rig = rig.reopened();
    let ids = ids_of(&rig.library().await);
    assert_eq!(ids.len(), 115);
    assert!(!ids.contains(&removed), "the bundle came back: {removed}");

    rig.save_library(Vec::new()).await;
    assert!(rig.reopened().library().await.is_empty());
}

#[tokio::test]
async fn sb9_rup_board_library_lists_items() {
    let rig = Rig::new();
    rig.save_library(vec![
        library_item("flow", None),
        library_item("two", Some("Decide")),
    ])
    .await;
    let expected = json!([
        {"id": "flow", "name": "flow", "width": 70.0, "height": 20.0},
        {"id": "two", "name": "Decide", "width": 70.0, "height": 20.0},
    ]);
    assert_eq!(Value::Array(rig.library().await), expected);
    let other_home = rig
        .ok(&agent("a"), "board.library", json!({"home": "elsewhere"}))
        .await;
    assert_eq!(other_home["items"], expected);
}

#[tokio::test]
async fn sb9_placing_a_library_item_adds_its_elements_once() {
    let rig = Rig::new();
    rig.save_library(vec![
        library_item("flow", Some("Decide")),
        library_item("twin-a", Some("Twin")),
        library_item("twin-b", Some("Twin")),
    ])
    .await;
    let placer = agent("a");

    let one = rig.place(&placer, 1, "Decide", 0.0, 0.0).await.unwrap();
    assert_eq!(one["revision"], 2);
    let retried = rig.place(&placer, 1, "Decide", 0.0, 0.0).await.unwrap_err();
    assert_eq!(retried.code, code::CONFLICT);
    rig.place(&placer, 2, "flow", 500.0, 500.0).await.unwrap();

    let board = rig.read(&placer, "r1").await;
    let items = board["items"].as_array().unwrap();
    assert_eq!(items.len(), 6, "two sets of three live elements: {items:?}");
    let ids: std::collections::HashSet<&str> = items
        .iter()
        .map(|item| item["id"].as_str().unwrap())
        .collect();
    assert_eq!(ids.len(), 6);
    assert!(
        items
            .iter()
            .all(|item| item["owner"] == json!(placer) && item["id"] == item["element"]["id"])
    );

    let (first, second): (Vec<&Value>, Vec<&Value>) = items
        .iter()
        .partition(|item| item["element"]["x"].as_f64().unwrap() < 400.0);
    assert_eq!((first.len(), second.len()), (3, 3));
    let by_type = |kind: &str| {
        first
            .iter()
            .find(|item| item["element"]["type"] == kind)
            .unwrap()["element"]
            .clone()
    };
    let (rect, text, arrow) = (by_type("rectangle"), by_type("text"), by_type("arrow"));
    assert_eq!(
        (rect["x"].as_f64(), rect["y"].as_f64()),
        (Some(0.0), Some(0.0))
    );
    assert_eq!(
        (arrow["x"].as_f64(), arrow["y"].as_f64()),
        (Some(40.0), Some(10.0))
    );
    assert_eq!(text["containerId"], rect["id"]);
    assert_eq!(rect["boundElements"][0]["id"], text["id"]);
    assert_eq!(arrow["startBinding"]["elementId"], rect["id"]);
    assert_eq!(rect["groupIds"], text["groupIds"]);
    assert_ne!(rect["groupIds"], json!(["g"]));
    let second_group = second
        .iter()
        .find(|item| item["element"]["type"] == "rectangle")
        .unwrap()["element"]["groupIds"]
        .clone();
    assert_ne!(second_group, rect["groupIds"]);

    for key in ["Twin", "nothing"] {
        assert!(rig.place(&placer, 3, key, 0.0, 0.0).await.is_err(), "{key}");
    }
    assert_eq!(rig.read(&placer, "r1").await, board);
}

#[tokio::test]
async fn sb5_read_presence_returns_present_actors_with_age_and_expires_after_ttl() {
    let rig = Rig::new();
    heart(&rig, &Actor::user(), json!(["s1"]), json!("drawing")).await;

    rig.clock.store(6_000, Ordering::SeqCst);
    let r1 = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    assert_eq!(
        r1["actors"],
        json!([{
            "actor": Actor::user(),
            "holding": ["s1"],
            "acting": "drawing",
            "age_ms": 5_000,
        }])
    );
    let r2 = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r2"}))
        .await;
    assert_eq!(r2["actors"], json!([]));

    rig.clock.store(1_000 + PRESENCE_TTL_MS, Ordering::SeqCst);
    let expired = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    assert_eq!(expired["actors"], json!([]));
}

#[tokio::test]
async fn sb5_an_agents_board_edit_counts_as_presence() {
    let rig = Rig::new();
    rig.add(&agent("a1"), item("s1", 1.0, 2.0)).await;

    rig.clock.store(4_000, Ordering::SeqCst);
    let present = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    assert_eq!(
        present["actors"],
        json!([{
            "actor": agent("a1"),
            "holding": [],
            "age_ms": 3_000,
        }])
    );

    let err = rig
        .fail(
            &agent("a2"),
            "board.edit",
            json!({"home": "r1", "expectedRevision": 1, "ops": [{"op": "add", "item": item("s2", 3.0, 4.0)}]}),
        )
        .await;
    assert_eq!(err.code, code::CONFLICT);
    let after_conflict = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    assert_eq!(after_conflict["actors"].as_array().unwrap().len(), 1);

    heart(&rig, &Actor::user(), json!(["s1"]), json!("drawing")).await;
    rig.add(&Actor::user(), item("s3", 5.0, 6.0)).await;
    let with_user = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    let user = with_user["actors"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["actor"] == json!(Actor::user()))
        .unwrap();
    assert_eq!(user["holding"], json!(["s1"]));
    assert_eq!(user["acting"], json!("drawing"));

    rig.clock.store(1_000 + PRESENCE_TTL_MS, Ordering::SeqCst);
    let after_ttl = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    let actors = after_ttl["actors"].as_array().unwrap();
    assert!(
        actors
            .iter()
            .all(|entry| entry["actor"] != json!(agent("a1")))
    );
}

#[tokio::test]
async fn sb5_read_presence_is_ephemeral_and_writes_no_store_revision() {
    let rig = Rig::new();
    rig.add(&agent("a1"), item("s1", 1.0, 2.0)).await;
    heart(&rig, &Actor::user(), json!([]), Value::Null).await;

    let rev = rig.boards.revision();
    let before = rig
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    assert_eq!(before["actors"].as_array().unwrap().len(), 2);
    assert_eq!(rig.boards.revision(), rev);

    let reopened = rig.reopened();
    let after = reopened
        .ok(&Actor::user(), "board.readPresence", json!({"home": "r1"}))
        .await;
    assert_eq!(after["actors"], json!([]));
}
