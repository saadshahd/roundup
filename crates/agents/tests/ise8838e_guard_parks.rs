#![allow(clippy::unwrap_used, clippy::expect_used)]

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use agents::guard::{self, Kill, Park, Sample, Source};

struct Counting(mpsc::Sender<()>);

impl Source for Counting {
    fn sample(&mut self) -> Sample {
        self.0.send(()).unwrap();
        Sample {
            readings: Vec::new(),
            ram: 0,
            level: 1,
            helpers: Vec::new(),
            idle: guard::Verdict::default(),
            live: std::collections::HashSet::new(),
            listening: Default::default(),
        }
    }
    fn end(&mut self, _: u32, _: Kill) {}
}

#[test]
fn ise8838e_the_guard_parks_with_no_agent_program() {
    let (ticks, paused) = mpsc::channel::<()>();
    let (passes, passed) = mpsc::channel::<()>();
    let present = Arc::new(AtomicBool::new(false));
    let park = Park::default();
    let tick = guard::parked_without_program(
        park.clone(),
        {
            let present = Arc::clone(&present);
            move || present.load(Ordering::SeqCst)
        },
        move |_| paused.recv().is_ok(),
    );
    guard::spawn(
        Counting(passes),
        Some(0),
        false,
        tick,
        |_| {},
        |_, _| {},
        |_| {},
        |_, _| {},
    )
    .unwrap();

    for _ in 0..10 {
        ticks.send(()).unwrap();
    }
    assert!(
        passed.recv_timeout(Duration::from_millis(200)).is_err(),
        "no pass with no Agent program"
    );

    present.store(true, Ordering::SeqCst);
    park.wake();
    passed
        .recv_timeout(Duration::from_secs(10))
        .expect("a pass after a start");
}
