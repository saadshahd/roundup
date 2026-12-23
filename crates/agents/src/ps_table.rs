use std::io;
use std::time::Duration;

use tokio::time::Instant;

use crate::claude_code::background::POLL_MS;
use std::process::Stdio;
use std::sync::{Arc, Mutex};

pub(crate) const MAX_AGE: Duration = Duration::from_millis(POLL_MS as u64);

#[derive(Clone)]
pub(crate) struct PsSnapshot {
    pub(crate) at: i64,
    taken: Instant,
    listing: Arc<str>,
}

impl PsSnapshot {
    pub(crate) fn with_etime(&self) -> String {
        self.rows(true)
    }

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
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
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

#[derive(Default)]
pub(crate) struct PsTable {
    snapshot: Mutex<Option<PsSnapshot>>,
}

impl PsTable {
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

    #[tokio::test(start_paused = true)]
    async fn dl11566d_idle_agents_start_no_ps_in_60_s() {
        use crate::store::tests::{running_agent, shared_over_temp_dir};
        let (_dir, _bus, shared) = shared_over_temp_dir(Arc::new(|| 0));
        let mut shared = Arc::into_inner(shared).unwrap();
        let interval = MAX_AGE + Duration::from_millis(1);
        shared.scan.interval = interval;
        let shared = Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        });
        let signal = |id: &str, event: &str| {
            let payload = serde_json::json!({ "hook_event_name": event, "agent_id": "job" });
            let signal = crate::Observation::Signal(payload);
            shared
                .observe(contracts::Actor::daemon(), id, "1", signal)
                .unwrap();
        };
        let ids: Vec<String> = (0..22).map(|_| running_agent(&shared, None)).collect();
        for id in &ids {
            signal(id, "Stop");
            shared.scan_door(id, format!("no-program-of-{id}")).unwrap();
        }
        let minute = Duration::from_secs(60);
        tokio::time::sleep(minute).await;
        assert_eq!(ps_calls(), 0, "every turn has ended");

        let work = async |ids: &[String]| {
            for id in ids {
                signal(id, "UserPromptSubmit");
                signal(id, "SubagentStart");
                signal(id, "Stop");
            }
            let before = ps_calls();
            tokio::time::sleep(10 * interval).await;
            let polled = ps_calls() - before;
            for id in ids {
                signal(id, "SubagentStop");
            }
            let ended = ps_calls();
            tokio::time::sleep(minute).await;
            (polled, ps_calls() - ended)
        };
        let (one, after_one) = work(&ids[..1]).await;
        let (all, after_all) = work(&ids).await;
        assert!((9..=10).contains(&one), "{one} reads in 10 intervals");
        assert!((9..=10).contains(&all), "{all} reads for 22 jobs");
        assert!(after_one <= 1 && after_all <= 1, "one last read at most");
    }
}
