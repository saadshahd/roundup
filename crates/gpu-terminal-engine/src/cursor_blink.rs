use std::time::{Duration, Instant};

const PHASE: Duration = Duration::from_millis(600);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Surroundings {
    pub window_active: bool,
    pub reduce_motion: bool,
}

pub(crate) struct CursorBlink {
    lit_since: Instant,
    pub(crate) running: bool,
}

impl CursorBlink {
    pub(crate) fn new(now: Instant) -> Self {
        Self {
            lit_since: now,
            running: false,
        }
    }

    pub(crate) fn restart(&mut self, now: Instant) -> bool {
        let was_dark = self.running && !self.lit(now);
        self.lit_since = now;
        was_dark
    }

    pub(crate) fn lit(&self, now: Instant) -> bool {
        self.phases(now).is_multiple_of(2)
    }

    fn phases(&self, now: Instant) -> u32 {
        let elapsed = now.saturating_duration_since(self.lit_since);
        u32::try_from(elapsed.as_millis() / PHASE.as_millis()).unwrap_or(0)
    }

    pub(crate) fn next_change(&self, now: Instant) -> Option<Duration> {
        let change = self.lit_since + PHASE * (self.phases(now) + 1);
        self.running.then(|| change.saturating_duration_since(now))
    }
}
