//! AMG9: when the guard reads: on a change, not on a tick.

use std::time::Duration;

/// Time between two readings while changes keep coming.
const TICK: Duration = Duration::from_secs(1);
/// Readings follow each `TICK` until this long passes with no change.
const SETTLE: Duration = Duration::from_secs(10);
/// A reading even when no change was seen.
const REPAIR: Duration = Duration::from_secs(30);

/// AMG9: when the next reading is due. A change makes one due within `TICK`; readings then follow
/// each `TICK` until `SETTLE` passes with no change; the `REPAIR` timer reads once whatever was seen.
pub struct Cadence {
    due: Duration,
    busy_until: Duration,
}

impl Cadence {
    /// The first reading is due at once.
    pub fn new() -> Self {
        Self {
            due: Duration::ZERO,
            busy_until: Duration::ZERO,
        }
    }

    /// A change was seen at `now`.
    pub fn changed(&mut self, now: Duration) {
        self.busy_until = now + SETTLE;
        self.due = self.due.min(now + TICK);
    }

    /// A reading was taken at `now`.
    pub fn read(&mut self, now: Duration) {
        self.due = now + if now < self.busy_until { TICK } else { REPAIR };
    }

    /// How long from `now` until the next reading.
    pub fn wait(&self, now: Duration) -> Duration {
        self.due.saturating_sub(now)
    }
}

impl Default for Cadence {
    fn default() -> Self {
        Self::new()
    }
}

/// What the sampler waits on: a change, or the end of a timeout.
pub enum Woken {
    Change,
    Timeout,
    Stop,
}

/// AMG9: a tick that returns when `cadence` says a reading is due. `wait` blocks for at most the
/// given time and says what ended it; `now` is the clock. AMG10: a tick given `busy` (an ended
/// Agent's process was left at the last reading) counts as a change, so readings follow each second.
pub fn on_change(
    mut wait: impl FnMut(Duration) -> Woken + Send + 'static,
    mut now: impl FnMut() -> Duration + Send + 'static,
) -> impl FnMut(bool) -> bool + Send + 'static {
    let mut cadence = Cadence::new();
    move |busy| {
        if busy {
            cadence.changed(now());
        }
        loop {
            match wait(cadence.wait(now())) {
                Woken::Change => cadence.changed(now()),
                Woken::Stop => return false,
                Woken::Timeout if cadence.wait(now()).is_zero() => {
                    cadence.read(now());
                    return true;
                }
                Woken::Timeout => {}
            }
        }
    }
}

/// `on_change` over a channel of change notices and the real clock.
pub fn on_changes(
    changes: std::sync::mpsc::Receiver<()>,
) -> impl FnMut(bool) -> bool + Send + 'static {
    use std::sync::mpsc::RecvTimeoutError;
    let start = std::time::Instant::now();
    on_change(
        move |limit| match changes.recv_timeout(limit) {
            Ok(()) => Woken::Change,
            Err(RecvTimeoutError::Timeout) => Woken::Timeout,
            Err(RecvTimeoutError::Disconnected) => Woken::Stop,
        },
        move || start.elapsed(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::guard::{Kill, Sample, Source, spawn};
    use std::collections::HashSet;
    use std::sync::{Arc, Mutex};

    /// AMG9: `spawn` over `on_change` with a virtual clock. `changes` are the seconds at which the
    /// platform reports a change; the run ends at `until`. Returns the second of each reading.
    fn amg9_run(changes: &[u64], until: u64) -> Vec<u64> {
        let clock = Arc::new(Mutex::new(Duration::ZERO));
        let mut queue: Vec<Duration> = changes
            .iter()
            .rev()
            .map(|s| Duration::from_secs(*s))
            .collect();
        struct Clocked(Arc<Mutex<Duration>>, Arc<Mutex<Vec<u64>>>);
        impl Source for Clocked {
            fn sample(&mut self) -> Sample {
                self.1
                    .lock()
                    .unwrap()
                    .push(self.0.lock().unwrap().as_secs());
                Sample {
                    readings: vec![],
                    ram: 64 << 30,
                    level: 1,
                    live: HashSet::new(),
                    helpers: vec![],
                    idle: crate::guard::Verdict::default(),
                }
            }
            fn end(&mut self, _: u32, _: Kill) {}
        }
        let reads = Arc::new(Mutex::new(vec![]));
        let (wait_clock, now_clock) = (Arc::clone(&clock), Arc::clone(&clock));
        let tick = on_change(
            move |limit| {
                let mut now = wait_clock.lock().unwrap();
                match queue.last() {
                    Some(t) if *t <= *now + limit => {
                        *now = (*t).max(*now);
                        queue.pop();
                        Woken::Change
                    }
                    _ if now.as_secs() + limit.as_secs() > until => Woken::Stop,
                    _ => {
                        *now += limit;
                        Woken::Timeout
                    }
                }
            },
            move || *now_clock.lock().unwrap(),
        );
        spawn(
            Clocked(clock, Arc::clone(&reads)),
            None,
            false,
            tick,
            drop,
            |_, _| {},
            drop,
        )
        .unwrap()
        .join()
        .unwrap();
        reads.lock().unwrap().clone()
    }

    #[test]
    fn amg9_quiet_trees_cause_no_reading_in_60_s() {
        assert_eq!(
            amg9_run(&[], 60),
            vec![0, 30, 60],
            "only the start and the repair timer read"
        );
    }

    #[test]
    fn amg9_a_start_an_end_or_a_pressure_change_is_read_within_1_s() {
        assert!(amg9_run(&[5], 8).contains(&6));
    }

    #[test]
    fn amg9_a_burst_is_read_each_second_until_10_s_are_quiet() {
        let burst: Vec<u64> = amg9_run(&[2, 4], 40)
            .into_iter()
            .filter(|t| *t > 0 && *t < 30)
            .collect();
        assert_eq!(burst, (3..=14).collect::<Vec<_>>());
    }

    #[test]
    fn amg9_the_repair_timer_reads_once_in_30_s() {
        assert_eq!(amg9_run(&[], 45), vec![0, 30]);
    }
}
