#![allow(clippy::unwrap_used, clippy::expect_used)]
#![allow(clippy::panic, clippy::indexing_slicing)]

use std::collections::HashSet;
use std::path::Path;
use std::sync::Arc;

use boards::Boards;
use contracts::Actor;
use provenance::Touches;
use rpc::{Bus, Ctx, Module, code};
use serde_json::{Value, json};
use tempfile::TempDir;

fn open(dir: &Path) -> Boards {
    Boards::open(dir, Bus::new()).unwrap()
}

async fn call(
    boards: &Boards,
    actor: &Actor,
    method: &str,
    params: Value,
) -> Result<Value, rpc::RpcError> {
    let ctx = Ctx {
        actor: actor.clone(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    boards.call(&ctx, method, params).await
}

fn flow() -> Value {
    json!({
        "id": "flow", "name": "Flow", "status": "published", "created": 1,
        "elements": [
            {"id": "a", "type": "rectangle", "x": 100.0, "y": 50.0, "width": 40.0, "height": 20.0,
             "groupIds": ["g"], "boundElements": [{"id": "arrow", "type": "arrow"}]},
            {"id": "arrow", "type": "arrow", "x": 140.0, "y": 60.0, "width": 30.0, "height": 0.0,
             "groupIds": ["g"], "startBinding": {"elementId": "a", "focus": 0, "gap": 1}, "endBinding": null},
        ],
    })
}

async fn save(boards: &Boards, items: Vec<Value>) {
    call(
        boards,
        &Actor::user(),
        "board.librarySave",
        json!({"libraryItems": items}),
    )
    .await
    .unwrap();
}

#[tokio::test]
async fn sb9_a_library_item_survives_close_and_daemon_restart() {
    let dir = TempDir::new().unwrap();
    let boards = open(dir.path());
    let mut renamed = flow();
    renamed["name"] = json!("Renamed");
    save(&boards, vec![renamed]).await;
    drop(boards);

    let again = open(dir.path());
    let read = call(&again, &Actor::user(), "board.libraryRead", json!({}))
        .await
        .unwrap();
    let items = read["libraryItems"].as_array().unwrap();
    assert_eq!(items.len(), 1);
    assert_eq!(items[0]["name"], "Renamed");
}

#[tokio::test]
async fn sb9_first_run_starts_from_the_bundled_library() {
    let dir = TempDir::new().unwrap();
    let boards = open(dir.path());
    let read = call(&boards, &Actor::user(), "board.libraryRead", json!({}))
        .await
        .unwrap();
    assert_eq!(read["libraryItems"].as_array().unwrap().len(), 116);
}

#[tokio::test]
async fn sb9_an_app_update_keeps_the_users_library() {
    let dir = TempDir::new().unwrap();
    let boards = open(dir.path());
    save(&boards, Vec::new()).await;
    drop(boards);

    let updated = open(dir.path());
    let read = call(&updated, &Actor::user(), "board.libraryRead", json!({}))
        .await
        .unwrap();
    assert_eq!(read["libraryItems"], json!([]));
    let listed = call(
        &updated,
        &Actor::user(),
        "board.library",
        json!({"home": "r1"}),
    )
    .await
    .unwrap();
    assert_eq!(listed["items"], json!([]));
}

#[tokio::test]
async fn sb9_rup_board_library_lists_items() {
    let dir = TempDir::new().unwrap();
    let boards = open(dir.path());
    let listed = call(
        &boards,
        &Actor::user(),
        "board.library",
        json!({"home": "r404"}),
    )
    .await
    .unwrap();
    assert_eq!(listed["items"].as_array().unwrap().len(), 116);
    save(&boards, vec![flow()]).await;
    let listed = call(
        &boards,
        &Actor::user(),
        "board.library",
        json!({"home": "r1"}),
    )
    .await
    .unwrap();
    assert_eq!(
        listed,
        json!({"items": [{"id": "flow", "name": "Flow", "width": 70.0, "height": 20.0}]})
    );
}

#[tokio::test]
async fn sb9_placing_a_library_item_adds_its_elements_once() {
    let dir = TempDir::new().unwrap();
    let boards = open(dir.path());
    save(&boards, vec![flow()]).await;
    let agent = Actor {
        kind: contracts::ActorKind::Agent,
        id: "a1".into(),
        parent: None,
    };
    let place = |revision: u64, x: f64| json!({"home": "r1", "expectedRevision": revision, "ops": [{"op": "place", "item": "Flow", "x": x, "y": 10.0}]});
    call(&boards, &agent, "board.edit", place(1, 0.0))
        .await
        .unwrap();
    let retried = call(&boards, &agent, "board.edit", place(1, 0.0))
        .await
        .unwrap_err();
    assert_eq!(retried.code, code::CONFLICT);
    call(&boards, &agent, "board.edit", place(2, 500.0))
        .await
        .unwrap();

    let board = call(&boards, &agent, "board.read", json!({"home": "r1"}))
        .await
        .unwrap();
    let items = board["items"].as_array().unwrap();
    assert_eq!(items.len(), 4);
    let ids: HashSet<_> = items.iter().map(|i| i["id"].as_str().unwrap()).collect();
    assert_eq!(ids.len(), 4);
    assert!(
        items
            .iter()
            .all(|i| i["owner"]["id"] == "a1" && i["id"] == i["element"]["id"])
    );
    let first: Vec<_> = items
        .iter()
        .filter(|i| i["element"]["x"].as_f64().unwrap() < 400.0)
        .collect();
    assert_eq!(first.len(), 2);
    let (rect, arrow) = if first[0]["element"]["type"] == "rectangle" {
        (first[0], first[1])
    } else {
        (first[1], first[0])
    };
    assert_eq!(rect["element"]["x"], 0.0);
    assert_eq!(rect["element"]["y"], 10.0);
    assert_eq!(arrow["element"]["x"], 40.0);
    assert_eq!(rect["element"]["boundElements"][0]["id"], arrow["id"]);
    assert_eq!(arrow["element"]["startBinding"]["elementId"], rect["id"]);
    assert_eq!(rect["element"]["groupIds"], arrow["element"]["groupIds"]);
    assert_ne!(rect["element"]["groupIds"][0], "g");

    let unknown = json!({"home": "r1", "expectedRevision": 3, "ops": [
        {"op": "place", "item": "Flow", "x": 1.0, "y": 1.0},
        {"op": "place", "item": "Nothing", "x": 1.0, "y": 1.0}]});
    let refused = call(&boards, &agent, "board.edit", unknown)
        .await
        .unwrap_err();
    assert_eq!(refused.code, code::NOT_FOUND);
    let after = call(&boards, &agent, "board.read", json!({"home": "r1"}))
        .await
        .unwrap();
    assert_eq!(after["items"].as_array().unwrap().len(), 4);
    assert_eq!(after["revision"], 3);
}
