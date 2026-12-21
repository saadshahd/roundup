//! DS9740a, DS9740b: one `ps` read serves every reader of the process table in a poll interval.

use std::io;
use std::time::Duration;

use tokio::time::Instant;

use crate::claude_code::background::POLL_MS;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

/// A snapshot no older than this is served to any reader; the poll of work that outlives a Stop.
pub(crate) const MAX_AGE: Duration = Duration::from_millis(POLL_MS as u64);

/// The table as one `ps` prints it, and the Unix millisecond it was read at.
#[derive(Clone)]
pub(crate) struct PsSnapshot {
    pub(crate) at: i64,
    taken: Instant,
    listing: Arc<str>,
}

impl PsSnapshot {
    /// `pid ppid etime args`, which `claude_code::background::snapshot` reads.
    pub(crate) fn with_etime(&self) -> String {
        self.rows(true)
    }

    /// `pid ppid comm args`, which `scan` reads. A `comm` holding a space spills into `args`
    /// there as it did when `ps` printed only those columns.
    pub(crate) fn with_comm(&self) -> String {
        self.rows(false)
    }

    fn rows(&self, etime: bool) -> String {
        let mut out = String::with_capacity(self.listing.len());
        for line in self.listing.lines() {
            let Some((pid, rest)) = line.trim_start().split_once(char::is_whitespace) else {
                continue;
            };
            let Some((ppid, rest)) = rest.trim_start().split_once(char::is_whitespace) else {
                continue;
            };
            let Some((age, rest)) = rest.trim_start().split_once(char::is_whitespace) else {
                continue;
            };
            let rest = rest.trim_start();
            out.push_str(pid);
            out.push(' ');
            out.push_str(ppid);
            out.push(' ');
            if etime {
                out.push_str(age);
                out.push(' ');
                out.push_str(rest.split_once(char::is_whitespace).map_or("", |r| r.1));
            } else {
                out.push_str(rest);
            }
            out.push('\n');
        }
        out
    }
}

impl crate::Shared {
    /// The Daemon's snapshot of the process table, at most `max_age` old.
    pub(crate) async fn ps_rows(&self, max_age: Duration) -> io::Result<PsSnapshot> {
        let me = self
            .me
            .upgrade()
            .ok_or_else(|| io::Error::other("the Daemon is stopping"))?;
        tokio::task::spawn_blocking(move || me.scan.table.read(&*me.clock, max_age))
            .await
            .map_err(io::Error::other)?
    }
}

/// The snapshot the Daemon holds. The lock is kept across a read, so readers that arrive while
/// one runs take its result instead of starting another.
#[derive(Default)]
pub(crate) struct PsTable {
    snapshot: Mutex<Option<PsSnapshot>>,
}

impl PsTable {
    /// The kept snapshot when it is at most `max_age` old on `clock`, else a new read; a failed
    /// read is the caller's error and the old snapshot is dropped, never served.
    pub(crate) fn read(
        &self,
        clock: &dyn Fn() -> i64,
        max_age: Duration,
    ) -> io::Result<PsSnapshot> {
        let mut snapshot = self
            .snapshot
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if let Some(found) = snapshot.as_ref()
            && found.taken.elapsed() <= max_age
        {
            return Ok(found.clone());
        }
        *snapshot = None;
        let (at, taken) = (clock(), Instant::now());
        let listing = ps()?;
        let found = PsSnapshot {
            at,
            taken,
            listing: listing.into(),
        };
        *snapshot = Some(found.clone());
        Ok(found)
    }
}

/// Every process with its age and name, as `ps` prints them on macOS and Linux.
fn ps() -> io::Result<String> {
    let out = rpc::busy::output(
        rpc::busy::command("ps")
            .args(["-ax", "-ww", "-o", "pid=,ppid=,etime=,comm=,args="])
            .stderr(Stdio::null()),
    )?;
    if !out.status.success() {
        return Err(io::Error::other(format!("ps exited {}", out.status)));
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::agent::Runs;
    use std::sync::Arc;

    fn ps_calls() -> u64 {
        rpc::busy::snapshot()
            .into_iter()
            .filter(|row| row.kind == contracts::BusyKind::Spawn && row.name == "ps")
            .map(|row| row.calls)
            .sum()
    }

    fn clock() -> i64 {
        0
    }

    #[tokio::test(start_paused = true)]
    async fn ds9740a_ten_watched_agents_start_one_ps_per_poll() {
        let table = PsTable::default();
        for _ in 0..10 {
            table.read(&clock, MAX_AGE).unwrap();
        }
        assert_eq!(ps_calls(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn ds9740a_a_second_reader_inside_the_age_bound_starts_no_ps() {
        let table = PsTable::default();
        table.read(&clock, MAX_AGE).unwrap();
        tokio::time::advance(MAX_AGE).await;
        let snapshot = table.read(&clock, MAX_AGE).unwrap();
        assert_eq!(ps_calls(), 1);
        assert!(!snapshot.with_comm().is_empty());
        assert!(!snapshot.with_etime().is_empty());
    }

    #[tokio::test(start_paused = true)]
    async fn ds9740b_a_snapshot_older_than_the_bound_is_read_again() {
        let table = PsTable::default();
        table.read(&clock, MAX_AGE).unwrap();
        tokio::time::advance(MAX_AGE + Duration::from_millis(1)).await;
        table.read(&clock, MAX_AGE).unwrap();
        assert_eq!(ps_calls(), 2);
    }

    fn make_idle(shared: &crate::Shared, id: &str) {
        let mut runs = shared.runs();
        let agent = Runs::agent_mut(&mut *runs, id).unwrap();
        let crate::Slot::Running(run) = &mut agent.slot else {
            panic!("not running")
        };
        let idle = contracts::Status {
            kind: contracts::Kind::Idle,
            label: "idle".into(),
            since: 0,
            finished: "0".into(),
            waiting: None,
        };
        run.observe(crate::Observation::Restored(idle));
    }

    async fn settle_ps(expected: u64) {
        for _ in 0..200 {
            if ps_calls() >= expected {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
            tokio::task::yield_now().await;
        }
        std::thread::sleep(Duration::from_millis(100));
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn dl11566d_idle_agents_start_no_ps_in_60_s() {
        let (_dir, _bus, shared) = crate::store::tests::shared_over_temp_dir(Arc::new(|| 0));
        let Ok(mut owned) = Arc::try_unwrap(shared) else {
            panic!("a second holder of Shared")
        };
        let shared = Arc::new_cyclic(|me| {
            owned.me = me.clone();
            owned
        });
        let ids: Vec<String> = (0..22)
            .map(|door| {
                let id = crate::store::tests::running_agent(&shared, None);
                shared
                    .scan_door(&id, format!("/p/{door}.settings.json"))
                    .unwrap();
                make_idle(&shared, &id);
                assert_eq!(
                    shared.runs().slot(&id).and_then(|slot| match slot {
                        crate::Slot::Running(run) => run.view().status.as_ref().map(|s| s.kind),
                        _ => None,
                    }),
                    Some(contracts::Kind::Idle)
                );
                id
            })
            .collect();
        for _ in 0..30 {
            tokio::time::advance(Duration::from_secs(2)).await;
            tokio::task::yield_now().await;
        }
        assert_eq!(ps_calls(), 0);

        let stray = contracts::agent::Stray {
            pid: 1,
            command: "sleep".into(),
        };
        {
            let mut runs = shared.runs();
            let agent = Runs::agent_mut(&mut *runs, &ids[0]).unwrap();
            agent.facts.strays = vec![stray];
        }
        shared.events.observed.notify_waiters();
        for _ in 0..10 {
            tokio::task::yield_now().await;
        }
        for round in 1..=3 {
            tokio::time::advance(Duration::from_millis(2001)).await;
            settle_ps(round).await;
            assert_eq!(ps_calls(), round);
        }

        {
            let mut runs = shared.runs();
            let agent = Runs::agent_mut(&mut *runs, &ids[0]).unwrap();
            agent.facts.strays.clear();
        }
        tokio::time::advance(Duration::from_millis(2001)).await;
        settle_ps(4).await;
        let after_end = ps_calls();
        assert!(after_end <= 4);
        for _ in 0..10 {
            tokio::time::advance(Duration::from_secs(2)).await;
            tokio::task::yield_now().await;
        }
        assert_eq!(ps_calls(), after_end);
    }
}
