use std::io;
use std::time::Duration;

use tokio::time::Instant;

use crate::claude_code::background::POLL_MS;
#[cfg(not(target_vendor = "apple"))]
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
    pub(crate) async fn ps_rows(&self, max_age: Duration) -> io::Result<PsSnapshot> {
        let me = self
            .me
            .upgrade()
            .ok_or_else(|| io::Error::other("the Daemon is stopping"))?;
        crate::lane::unlaned()
            .joined(move || me.scan.table.read(&*me.clock, max_age))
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

#[cfg(target_vendor = "apple")]
fn format_etime(secs: u64) -> String {
    let days = secs / 86_400;
    let rem = secs % 86_400;
    let hours = rem / 3_600;
    let mins = (rem % 3_600) / 60;
    let s = rem % 60;
    if days > 0 {
        format!("{days}-{hours:02}:{mins:02}:{s:02}")
    } else if hours > 0 {
        format!("{hours:02}:{mins:02}:{s:02}")
    } else {
        format!("{mins:02}:{s:02}")
    }
}

#[cfg(target_vendor = "apple")]
fn format_pids(pids: &[u32]) -> String {
    use std::fmt::Write;
    use sysinfo::{Pid, ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};

    let ids: Vec<Pid> = pids.iter().map(|&pid| Pid::from_u32(pid)).collect();
    let mut system = System::new();
    system.refresh_processes_specifics(
        ProcessesToUpdate::Some(&ids),
        true,
        ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always),
    );
    let mut out = String::with_capacity(ids.len() * 64);
    for id in ids {
        let Some(proc) = system.process(id) else {
            continue;
        };
        if proc.thread_kind().is_some() {
            continue;
        }
        let pid = id.as_u32();
        let ppid = proc.parent().map_or(0, Pid::as_u32);
        let etime = format_etime(proc.run_time());
        let raw_name = proc.name().to_string_lossy();
        let comm: String = if raw_name.is_empty() {
            "-".to_owned()
        } else {
            raw_name
                .chars()
                .map(|c| if c.is_whitespace() { '_' } else { c })
                .collect()
        };
        let _ = write!(out, "{pid} {ppid} {etime} {comm}");
        let cmd = proc.cmd();
        if cmd.is_empty() {
            out.push(' ');
            out.push_str(&comm);
        } else {
            for arg in cmd {
                out.push(' ');
                for ch in arg.to_string_lossy().chars() {
                    out.push(if ch == '\n' || ch == '\r' { ' ' } else { ch });
                }
            }
        }
        out.push('\n');
    }
    out
}

#[cfg(target_vendor = "apple")]
fn ps() -> io::Result<String> {
    let _busy = rpc::busy::pass("ps_table");
    let pids = libproc::processes::pids_by_type(libproc::processes::ProcFilter::All)?;
    Ok(format_pids(&pids))
}

#[cfg(not(target_vendor = "apple"))]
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
            .filter(|row| {
                if cfg!(target_vendor = "apple") {
                    row.kind == contracts::BusyKind::Pass && row.name == "ps_table"
                } else {
                    row.kind == contracts::BusyKind::Spawn && row.name == "ps"
                }
            })
            .map(|row| row.calls)
            .sum()
    }

    #[cfg(target_vendor = "apple")]
    #[test]
    fn apple_ps_table_spawns_no_ps_and_parses_for_callers() {
        let table = PsTable::default();
        let snapshot = table.read(&clock, MAX_AGE).unwrap();
        let spawned: u64 = rpc::busy::snapshot()
            .into_iter()
            .filter(|row| row.kind == contracts::BusyKind::Spawn && row.name == "ps")
            .map(|row| row.calls)
            .sum();
        assert_eq!(
            spawned, 0,
            "in-process Apple reader must spawn 0 ps processes"
        );
        let parsed = crate::claude_code::background::snapshot(&snapshot.with_etime(), 0);
        let me = std::process::id();
        assert!(
            parsed.iter().any(|p| p.pid == me),
            "in-process snapshot should include current test pid {me}"
        );
        let comm = snapshot.with_comm();
        let mut scan_table = crate::scan::parse(&comm);
        let _ = crate::scan::strays(&mut scan_table, "nonexistent-marker", &[], &["claude"]);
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
