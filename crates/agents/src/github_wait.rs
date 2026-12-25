use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};

use backon::{BackoffBuilder, ExponentialBackoff, ExponentialBuilder};
use tokio::sync::watch;

use crate::pr_checks::Gap;

const AGAIN: Duration = Duration::from_secs(120);
const LONGEST: Duration = Duration::from_secs(900);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Limit {
    After(u64),
    Reset(u64),
    Unsaid,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Phase {
    Open,
    Closed { until: u64 },
    Testing { until: u64 },
}

pub struct GithubWait {
    phase: watch::Sender<Phase>,
    steps: Mutex<ExponentialBackoff>,
}

fn steps() -> ExponentialBackoff {
    ExponentialBuilder::default()
        .with_min_delay(AGAIN)
        .with_max_delay(LONGEST)
        .without_max_times()
        .build()
}

impl Default for GithubWait {
    fn default() -> Self {
        Self {
            phase: watch::Sender::new(Phase::Open),
            steps: Mutex::new(steps()),
        }
    }
}

impl GithubWait {
    pub(crate) fn enter(&self, now: u64) -> Option<Pass<'_>> {
        let mut test = false;
        let mut open = false;
        self.phase.send_if_modified(|phase| match *phase {
            Phase::Open => {
                open = true;
                false
            }
            Phase::Closed { until } if now >= until => {
                *phase = Phase::Testing { until };
                test = true;
                true
            }
            Phase::Closed { .. } | Phase::Testing { .. } => false,
        });
        (open || test).then(|| Pass {
            wait: self,
            test,
            now,
            begun: Instant::now(),
            ended: false,
        })
    }

    pub(crate) fn refusing(&self) -> bool {
        *self.phase.borrow() != Phase::Open
    }

    pub async fn ready(&self, now: u64) {
        let begun = tokio::time::Instant::now();
        let mut phases = self.phase.subscribe();
        loop {
            let phase = *phases.borrow_and_update();
            let changed = match phase {
                Phase::Open => return,
                Phase::Testing { .. } => phases.changed().await,
                Phase::Closed { until } => {
                    let left = until.saturating_sub(now + begun.elapsed().as_secs());
                    tokio::select! {
                        () = tokio::time::sleep(Duration::from_secs(left)) => return,
                        changed = phases.changed() => changed,
                    }
                }
            };
            if changed.is_err() {
                return;
            }
        }
    }

    fn until(&self, limit: Limit, now: u64) -> u64 {
        match limit {
            Limit::After(seconds) => now.saturating_add(seconds),
            Limit::Reset(at) => at,
            Limit::Unsaid => {
                let mut steps = self.steps.lock().unwrap_or_else(PoisonError::into_inner);
                now + steps.next().unwrap_or(LONGEST).as_secs()
            }
        }
    }

    fn end(&self, test: bool, now: u64, gap: Option<Gap>) {
        self.phase.send_if_modified(|phase| {
            let next = match (*phase, gap) {
                (Phase::Open, Some(Gap::Limited(limit))) => {
                    let until = self.until(limit, now);
                    log::warn!("GitHub is refusing calls; next try at {}", time(until));
                    Phase::Closed { until }
                }
                (Phase::Testing { .. }, Some(Gap::Limited(limit))) if test => Phase::Closed {
                    until: self.until(limit, now),
                },
                (Phase::Closed { until }, Some(Gap::Limited(limit))) if limit != Limit::Unsaid => {
                    Phase::Closed {
                        until: until.max(self.until(limit, now)),
                    }
                }
                (Phase::Testing { .. }, None) if test => {
                    *self.steps.lock().unwrap_or_else(PoisonError::into_inner) = steps();
                    log::info!("GitHub answers again");
                    Phase::Open
                }
                (Phase::Testing { until }, Some(Gap::Paused)) if test => Phase::Closed { until },
                (Phase::Testing { .. }, Some(_)) if test => Phase::Closed {
                    until: now + AGAIN.as_secs(),
                },
                (unchanged, _) => unchanged,
            };
            let moved = next != *phase;
            *phase = next;
            moved
        });
    }
}

fn time(at: u64) -> String {
    i64::try_from(at)
        .ok()
        .and_then(|at| jiff::Timestamp::from_second(at).ok())
        .map_or_else(|| at.to_string(), |at| at.to_string())
}

pub(crate) struct Pass<'a> {
    wait: &'a GithubWait,
    test: bool,
    now: u64,
    begun: Instant,
    ended: bool,
}

impl Pass<'_> {
    pub(crate) fn end(mut self, gap: Option<Gap>) {
        self.settle(gap);
    }

    fn settle(&mut self, gap: Option<Gap>) {
        if !std::mem::replace(&mut self.ended, true) {
            let now = self.now + self.begun.elapsed().as_secs();
            self.wait.end(self.test, now, gap);
        }
    }
}

impl Drop for Pass<'_> {
    fn drop(&mut self) {
        self.settle(Some(Gap::ReadFailed));
    }
}

#[cfg(test)]
mod tests;
