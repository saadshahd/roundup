//! EVP8930b: the order lock covers numbering, never a write to the log.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]

use std::sync::mpsc;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use contracts::{Actor, Event, EventData};
use rpc::{Bus, EventLog, RpcError};

fn spawn_thread<T: Send + 'static>(
    work: impl FnOnce() -> T + Send + 'static,
) -> std::thread::JoinHandle<T> {
    match std::thread::Builder::new().spawn(work) {
        Ok(started) => started,
        Err(err) => panic!("a test thread starts: {err}"),
    }
}

struct Stalled {
    entered: mpsc::Sender<()>,
    release: Mutex<mpsc::Receiver<()>>,
}

impl EventLog for Stalled {
    fn append(&self, event: &Event) -> Result<u64, RpcError> {
        Ok(event.seq.unwrap_or(1))
    }

    fn read(&self, _after: u64, _limit: usize) -> Result<Vec<(u64, bytes::Bytes)>, RpcError> {
        Ok(Vec::new())
    }

    fn bounds(&self) -> Result<(u64, u64), RpcError> {
        Ok((1, 0))
    }

    fn flush(&self) -> Result<(), RpcError> {
        self.entered.send(()).unwrap();
        let _ = self.release.lock().unwrap().recv();
        Ok(())
    }
}

#[test]
fn evp8930b_a_stalled_log_writer_does_not_hold_emit() {
    let (entered, stalled) = mpsc::channel();
    let (release, released) = mpsc::channel();
    let bus = Bus::with_log(Arc::new(Stalled {
        entered,
        release: Mutex::new(released),
    }));
    let mut live = bus.subscribe();

    let first = {
        let bus = bus.clone();
        spawn_thread(move || bus.emit(Actor::user(), EventData::RailChanged))
    };
    stalled.recv_timeout(Duration::from_secs(5)).unwrap();

    let (done, emitted) = mpsc::channel();
    let burst = {
        let bus = bus.clone();
        spawn_thread(move || {
            for _ in 0..3 {
                bus.emit(Actor::user(), EventData::DeliverableChanged);
                done.send(()).unwrap();
            }
        })
    };
    for _ in 0..3 {
        emitted.recv_timeout(Duration::from_secs(5)).unwrap();
    }
    burst.join().unwrap();

    release.send(()).unwrap();
    release.send(()).unwrap();
    first.join().unwrap();
    let seen: Vec<_> = (0..4).map(|_| live.try_recv().unwrap().seq).collect();
    assert_eq!(seen, [Some(1), Some(2), Some(3), Some(4)]);
    assert!(live.try_recv().is_err());
}
