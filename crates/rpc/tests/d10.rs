//! D10: an Event the log refuses reaches no subscriber, so every Event a subscriber sees is numbered.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::Arc;

use contracts::{Actor, Event, EventData};
use rpc::{Bus, EventLog, RpcError, code};

struct Refusing;

impl EventLog for Refusing {
    fn append(&self, _event: &Event) -> Result<u64, RpcError> {
        Err(RpcError::new(code::INTERNAL, "disk full"))
    }

    fn read(&self, _after: u64, _limit: usize) -> Result<Vec<(u64, bytes::Bytes)>, RpcError> {
        Ok(Vec::new())
    }

    fn bounds(&self) -> Result<(u64, u64), RpcError> {
        Ok((1, 0))
    }
}

struct Unnumbered;

impl EventLog for Unnumbered {
    fn append(&self, _event: &Event) -> Result<u64, RpcError> {
        Err(RpcError::new(code::INTERNAL, "read only"))
    }

    fn read(&self, after: u64, _limit: usize) -> Result<Vec<(u64, bytes::Bytes)>, RpcError> {
        let json = br#"{"actor":{"kind":"user","id":"you","parent":null},"name":"terminal.exited","data":{"id":"2","code":0}}"#;
        Ok((after < 7)
            .then(|| (7, bytes::Bytes::from_static(json)))
            .into_iter()
            .collect())
    }

    fn bounds(&self) -> Result<(u64, u64), RpcError> {
        Ok((7, 7))
    }
}

#[tokio::test]
async fn d10_an_event_saved_without_its_number_is_sent_with_it() {
    let bus = Bus::with_log(Arc::new(Unnumbered));
    let mut kept = bus
        .subscribe_after(contracts::SubscribeParams {
            after: None,
            kept: true,
            names: None,
        })
        .unwrap();
    let line = kept.next_published().await.unwrap().line();
    let sent: serde_json::Value = serde_json::from_slice(&line).unwrap();
    assert_eq!(
        sent["params"],
        serde_json::json!({
            "seq": 7,
            "actor": {"kind": "user", "id": "you", "parent": null},
            "name": "terminal.exited",
            "data": {"id": "2", "code": 0}
        })
    );
}

#[test]
fn d10_an_event_the_log_refuses_reaches_no_subscriber() {
    let bus = Bus::with_log(Arc::new(Refusing));
    let mut receiver = bus.subscribe();
    bus.emit(Actor::user(), EventData::RailChanged);
    assert!(receiver.try_recv().is_err());
}
