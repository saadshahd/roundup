#![allow(clippy::unwrap_used)]
use std::sync::Arc;

use contracts::Actor;
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::{Value, json};

#[tokio::test]
async fn oc8734a_a_write_moves_the_revision_and_a_read_does_not() {
    let dir = tempfile::tempdir().unwrap();
    let pads = Pads::open(dir.path(), Bus::new()).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let start = pads.revision().unwrap();
    pads.call(&ctx, "pad.list", Value::Null).await.unwrap();
    assert_eq!(pads.revision(), Some(start));
    pads.call(&ctx, "pad.create", json!({"name": "plan", "text": "one"}))
        .await
        .unwrap();
    let written = pads.revision().unwrap();
    assert_ne!(written, start);
    pads.call(&ctx, "pad.list", Value::Null).await.unwrap();
    assert_eq!(pads.revision(), Some(written));
}
