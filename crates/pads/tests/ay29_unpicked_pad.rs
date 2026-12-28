#![allow(clippy::unwrap_used)]
use std::sync::Arc;

use contracts::Actor;
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::json;

#[tokio::test]
async fn ay29_an_unpicked_pick_block_in_a_linked_pad_is_needs_you() {
    let dir = tempfile::tempdir().unwrap();
    let pads = Pads::open(dir.path(), Bus::new()).unwrap();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: Bus::new(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let text = "## Colors\n\n````pick\nagent: alpha\n--- Red\n--- Blue\n````\n";
    pads.call(&ctx, "pad.create", json!({"name": "notes", "text": text}))
        .await
        .unwrap();
    pads.call(
        &ctx,
        "pad.create",
        json!({"name": "plain", "text": "no pick"}),
    )
    .await
    .unwrap();
    let linked = "Flip through [Colors](roundup://pad/notes?project=k) to compare.";
    assert_eq!(
        pads.waiting_in(linked).unwrap().as_deref(),
        Some("1 pick waits")
    );
    assert_eq!(pads.waiting_in("See notes for the colors.").unwrap(), None);
    assert_eq!(
        pads.waiting_in("[Plain](roundup://pad/plain?project=k)")
            .unwrap(),
        None
    );
    pads.call(
        &ctx,
        "pad.pick",
        json!({"name": "notes", "block": "pick 1 under “Colors”", "letter": "B", "body": "picked B"}),
    )
    .await
    .unwrap();
    assert_eq!(pads.waiting_in(linked).unwrap(), None);
}
