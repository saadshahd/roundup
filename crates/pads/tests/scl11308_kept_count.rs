#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
use contracts::Actor;
use pads::Pads;
use provenance::Touches;
use rpc::{Bus, Ctx, Module};
use serde_json::json;
use std::sync::Arc;

async fn settled(orders: &[&str]) -> (u32, Vec<String>) {
    let dir = tempfile::tempdir().unwrap();
    let bus = Bus::new();
    let ctx = Ctx {
        actor: Actor::user(),
        bus: bus.clone(),
        touches: Arc::new(Touches::in_memory().unwrap()),
    };
    let pads = Pads::open(dir.path(), bus).unwrap();
    for name in ["audit", "scratch"] {
        pads.call(&ctx, "pad.create", json!({"name":name,"text":"t"}))
            .await
            .unwrap();
        pads.call(&ctx, "pad.move", json!({"name":name,"home":"w1"}))
            .await
            .unwrap();
    }
    let orders: Vec<String> = orders.iter().map(|order| (*order).to_owned()).collect();
    pads.settle(&ctx, "w1", 1, &orders).unwrap();
    let stored = pads.last_settle("w1", 0).unwrap();
    let cleared = stored.cleared.into_iter().map(|pad| pad.name).collect();
    (stored.kept, cleared)
}

#[tokio::test]
async fn scl11308a_the_kept_count_includes_a_pad_an_open_order_names() {
    let (kept, cleared) = settled(&["Read the Pad audit"]).await;
    assert_eq!(kept, 1);
    assert_eq!(cleared, ["scratch"]);
}

#[tokio::test]
async fn scl11308b_the_kept_count_is_zero_when_no_order_names_a_pad() {
    let (kept, cleared) = settled(&["Fix 11308"]).await;
    assert_eq!(kept, 0);
    assert_eq!(cleared, ["audit", "scratch"]);
}
