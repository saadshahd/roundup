#![allow(clippy::unwrap_used)]
use std::sync::Arc;

use contracts::Actor;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::{Value, json};
use todos::Todos;

#[tokio::test]
async fn oc8734a_a_write_moves_the_revision_and_a_read_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let todos = Todos::open(dir.path(), Bus::new()).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let start = todos.revision().unwrap();
    todos.call(&ctx, "todo.list", Value::Null).await.unwrap();
    assert_eq!(todos.revision(), Some(start));
    todos
        .call(&ctx, "todo.create", json!({"title": "t"}))
        .await
        .unwrap();
    let written = todos.revision().unwrap();
    assert_ne!(written, start);
    todos.call(&ctx, "todo.list", Value::Null).await.unwrap();
    assert_eq!(todos.revision(), Some(written));
}
