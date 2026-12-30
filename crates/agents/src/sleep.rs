use std::sync::{Arc, Mutex};
use std::time::Duration;

use crate::{Agents, Clock};

const GAP_MS: i64 = 30_000;
const KEPT: usize = 64;
const CLOCK_READ: Duration = Duration::from_secs(30);

pub async fn wait_for_clock(now: impl Fn() -> i64, due: i64) {
    let mut read = tokio::time::interval(CLOCK_READ);
    loop {
        let left = due.saturating_sub(now()).max(0) as u64;
        if left == 0 {
            return;
        }
        let _ = tokio::time::timeout(Duration::from_millis(left), read.tick()).await;
    }
}

#[derive(Default)]
pub(crate) struct Sleeps {
    state: Mutex<State>,
}

#[derive(Default)]
struct State {
    awake: Option<Clock>,
    last: Option<(i64, i64)>,
    gaps: Vec<(i64, i64)>,
}

impl Sleeps {
    pub(crate) fn set_awake(&self, awake: Clock) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .awake = Some(awake);
    }

    pub(crate) fn set_awake_if_unset(&self, awake: Clock) {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .awake
            .get_or_insert(awake);
    }

    pub(crate) fn awake_ms(&self, wall: i64, at: i64) -> i64 {
        let mut state = self
            .state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(awake) = state.awake.clone() {
            let now = awake();
            if let Some((last_wall, last_awake)) = state.last.replace((wall, now)) {
                let gap = (wall - last_wall) - (now - last_awake);
                if gap >= GAP_MS {
                    state.gaps.push((wall - gap, wall));
                    if state.gaps.len() > KEPT {
                        state.gaps.remove(0);
                    }
                }
            }
        }
        let asleep: i64 = state
            .gaps
            .iter()
            .map(|&(from, to)| (to.min(wall) - from.max(at)).max(0))
            .sum();
        (wall - at - asleep).max(0)
    }
}

impl Agents {
    #[must_use]
    pub fn with_default_awake_clock(self, awake: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.shared
            .rail_view
            .sleeps
            .set_awake_if_unset(Arc::new(awake));
        self
    }

    #[must_use]
    pub fn with_awake_clock(self, awake: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.shared.rail_view.sleeps.set_awake(Arc::new(awake));
        self
    }
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicI64, Ordering};

    use super::*;

    #[test]
    fn dsg6_a_stall_counts_awake_minutes_only() {
        let wall = Arc::new(AtomicI64::new(0));
        let awake = Arc::new(AtomicI64::new(0));
        let sleeps = Sleeps::default();
        let clock = Arc::clone(&awake);
        sleeps.set_awake(Arc::new(move || clock.load(Ordering::SeqCst)));
        assert_eq!(sleeps.awake_ms(wall.load(Ordering::SeqCst), 0), 0);
        let day = 17 * 3600 * 1000;
        wall.store(day, Ordering::SeqCst);
        assert_eq!(sleeps.awake_ms(day, 0), 0);
        wall.store(day + 600_000, Ordering::SeqCst);
        awake.store(600_000, Ordering::SeqCst);
        assert_eq!(sleeps.awake_ms(day + 600_000, 0), 600_000);
        assert_eq!(sleeps.awake_ms(day + 600_000, day), 600_000);
    }
}
