#![allow(clippy::unwrap_used)]
use contracts::Actor;
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::json;
use std::sync::Arc;

#[tokio::test]
async fn pa17_a_failed_first_send_keeps_the_cleared_pads_for_the_next_note() {
    let dir = tempfile::tempdir().unwrap();
    let pads = Pads::open(dir.path(), Bus::new()).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    pads.call(&ctx, "pad.create", json!({"name": "alpha", "text": "x"}))
        .await
        .unwrap();
    pads.call(&ctx, "pad.move", json!({"name": "alpha", "home": "ws"}))
        .await
        .unwrap();
    let first = pads.settle(&ctx, "ws", 1).unwrap();
    assert_eq!(first.cleared.len(), 1);
    let again = pads.settle(&ctx, "ws", 2).unwrap();
    assert!(again.cleared.is_empty());
    let kept = pads.last_settle("ws").unwrap();
    assert_eq!(kept.project, first.project);
    assert_eq!(kept.cleared.len(), 1);
    assert_eq!(kept.cleared[0].name, first.cleared[0].name);
    assert_eq!(kept.cleared[0].operation, first.cleared[0].operation);
}
