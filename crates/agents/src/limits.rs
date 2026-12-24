use crate::auto_route::Reading;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::process::Stdio;
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) const BOUND: Duration = Duration::from_secs(10);

pub(crate) type Groups = Vec<(String, Reading)>;
pub(crate) type Reader = Arc<dyn Fn(i64) -> Result<Groups, String> + Send + Sync>;

pub(crate) fn unix_now() -> i64 {
    time::OffsetDateTime::now_utc().unix_timestamp()
}

pub(crate) fn run(
    bin: &OsStr,
    args: &[&str],
    input: &str,
    done: fn(&str) -> bool,
    bound: Duration,
) -> Result<String, String> {
    let mut command = rpc::busy::command(bin);
    command
        .args(args)
        .stdin(if input.is_empty() {
            Stdio::null()
        } else {
            Stdio::piped()
        })
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut child = command.spawn().map_err(|err| err.to_string())?;
    let mut stdin = child.stdin.take();
    if let Some(pipe) = stdin.as_mut() {
        let _ = pipe.write_all(input.as_bytes());
        let _ = pipe.flush();
    }
    let mut stdout = child.stdout.take().ok_or("no stdout")?;
    let (send, receive) = std::sync::mpsc::channel();
    crate::lane::thread("limits-read", move || {
        let mut buffer = [0u8; 4096];
        while let Ok(n) = stdout.read(&mut buffer) {
            if n == 0
                || send
                    .send(buffer.get(..n).unwrap_or_default().to_vec())
                    .is_err()
            {
                break;
            }
        }
    });
    let deadline = Instant::now() + bound;
    let mut seen = Vec::new();
    let mut finished = false;
    let outcome = loop {
        let left = deadline.saturating_duration_since(Instant::now());
        match receive.recv_timeout(left) {
            Ok(chunk) => {
                seen.extend(chunk);
                if done(&String::from_utf8_lossy(&seen)) {
                    finished = true;
                    break Ok(());
                }
            }
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break Ok(()),
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                break Err(format!("no answer within {}s", bound.as_secs()));
            }
        }
    };
    drop(stdin);
    if finished || outcome.is_err() {
        let _ = child.kill();
    }
    let status = child.wait().map_err(|err| err.to_string())?;
    outcome?;
    if !finished && !status.success() {
        return Err(format!("exited with {status}"));
    }
    Ok(String::from_utf8_lossy(&seen).into_owned())
}

pub(crate) fn never(_: &str) -> bool {
    false
}

pub(crate) struct Limits {
    readers: Vec<(&'static str, Reader)>,
    cache: Mutex<HashMap<(String, String), Reading>>,
    flights: Mutex<HashSet<&'static str>>,
    failed: Mutex<HashSet<String>>,
    landed: Condvar,
}

static GLOBAL: OnceLock<Arc<Limits>> = OnceLock::new();

pub(crate) fn global() -> &'static Arc<Limits> {
    GLOBAL.get_or_init(|| {
        let bound = BOUND;
        let readers: Vec<(&'static str, Reader)> = vec![
            (
                crate::claude_code::engines()
                    .first()
                    .map_or("claude-code", |own| own.0),
                Arc::new(move |now| crate::claude_code::read_limits(now, bound)),
            ),
            (
                crate::codex::engine().0,
                Arc::new(move |now| crate::codex::read_limits(now, bound)),
            ),
            (
                crate::agy::engine().0,
                Arc::new(move |now| crate::agy::read_limits(now, bound)),
            ),
        ];
        Limits::new(readers)
    })
}

impl Limits {
    pub(crate) fn new(readers: Vec<(&'static str, Reader)>) -> Arc<Self> {
        Arc::new(Self {
            readers,
            cache: Mutex::default(),
            flights: Mutex::default(),
            failed: Mutex::default(),
            landed: Condvar::new(),
        })
    }

    pub(crate) fn reading(&self, engine: &str, group: &str, none: Reading) -> Reading {
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match cache.get(&(engine.to_owned(), group.to_owned())) {
            Some(kept) => Reading {
                headroom: crate::auto_route::QuotaHeadroom {
                    cost_weight: none.headroom.cost_weight,
                    ..kept.headroom
                },
                ..*kept
            },
            None => none,
        }
    }

    pub(crate) fn reads(&self, engine: &str) -> bool {
        self.readers.iter().any(|(id, _)| *id == engine)
    }

    pub(crate) fn settle(&self, engine: &str, read: Result<Groups, String>, now: i64) {
        match read {
            Ok(groups) => {
                self.failed
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(engine);
                let mut cache = self
                    .cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                for (group, reading) in groups {
                    cache.insert((engine.to_owned(), group), reading.read_at(now));
                }
            }
            Err(reason) => {
                log::debug!("limits: {engine} was not read: {reason}");
                self.failed
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(engine.to_owned());
            }
        }
    }

    pub(crate) fn groups(&self, engine: &str) -> Vec<(String, Reading)> {
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut kept: Vec<(String, Reading)> = cache
            .iter()
            .filter(|((own, _), _)| own == engine)
            .map(|((_, group), reading)| (group.clone(), *reading))
            .collect();
        kept.sort_by(|a, b| a.0.cmp(&b.0));
        kept
    }

    pub(crate) fn failed(&self, engine: &str) -> bool {
        self.failed
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .contains(engine)
    }

    pub(crate) fn wait_idle(&self, bound: Duration) {
        let flights = self
            .flights
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let _ = self
            .landed
            .wait_timeout_while(flights, bound, |flights| !flights.is_empty());
    }

    pub(crate) fn refresh(self: &Arc<Self>, engine: &str) {
        let Some((id, reader)) = self.readers.iter().find(|(id, _)| *id == engine) else {
            return;
        };
        let started = self
            .flights
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(id);
        if !started {
            return;
        }
        let (me, id, reader) = (Arc::clone(self), *id, Arc::clone(reader));
        crate::lane::thread("limits-refresh", move || {
            let now = unix_now();
            me.settle(id, reader(now), now);
            me.flights
                .lock()
                .unwrap_or_else(std::sync::PoisonError::into_inner)
                .remove(id);
            me.landed.notify_all();
        });
    }

    pub(crate) fn refresh_all(self: &Arc<Self>) {
        for (id, _) in &self.readers {
            self.refresh(id);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicUsize, Ordering};

    fn reading(used: f64) -> Reading {
        Reading::from_windows(
            &[crate::auto_route::Window {
                used_pct: used,
                resets_at: 1000,
                window_secs: 500,
            }],
            0,
            1.0,
        )
    }

    fn one(group: &str, used: f64) -> Result<Groups, String> {
        Ok(vec![(group.to_owned(), reading(used))])
    }

    fn idle(limits: &Limits) {
        let flights = limits.flights.lock().unwrap();
        let (_guard, timeout) = limits
            .landed
            .wait_timeout_while(flights, Duration::from_secs(5), |f| !f.is_empty())
            .unwrap();
        assert!(!timeout.timed_out());
    }

    #[test]
    fn ar8_a_start_does_not_wait_for_a_slow_read() {
        let (release, gate) = std::sync::mpsc::channel::<()>();
        let gate = Mutex::new(gate);
        let finished = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let slow: Reader = Arc::new({
            let finished = Arc::clone(&finished);
            move |_| {
                gate.lock().unwrap().recv().unwrap();
                finished.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                one("", 10.0)
            }
        });
        let limits = Limits::new(vec![("e", slow)]);
        limits.refresh("e");
        let seen = limits.reading("e", "", Reading::unknown(1.0));
        assert_eq!(finished.load(std::sync::atomic::Ordering::SeqCst), 0);
        assert_eq!(seen.read_at, None);
        release.send(()).unwrap();
        idle(&limits);
        let seen = limits.reading("e", "", Reading::unknown(1.0));
        assert!((seen.headroom.remaining_pct - 90.0).abs() < 1e-9);
    }

    #[test]
    fn ar8_a_failed_read_keeps_the_last_good_reading_with_its_time() {
        let limits = Limits::new(vec![("e", Arc::new(|_| Err("down".into())) as Reader)]);
        limits.settle("e", one("", 40.0), 111);
        limits.settle("e", Err("hung".into()), 222);
        let kept = limits.reading("e", "", Reading::unknown(1.0));
        assert_eq!(kept.read_at, Some(111));
        assert!((kept.headroom.remaining_pct - 60.0).abs() < 1e-9);
    }

    #[test]
    fn ar8_a_missing_command_reads_as_no_reading_and_starts_still_work() {
        let limits = Limits::new(vec![(
            "e",
            Arc::new(|_| {
                run(
                    OsStr::new("/nonexistent/roundup-bin"),
                    &[],
                    "",
                    never,
                    BOUND,
                )
                .map(|_| Vec::new())
            }) as Reader,
        )]);
        limits.refresh("e");
        idle(&limits);
        assert_eq!(limits.reading("e", "", Reading::unknown(1.0)).read_at, None);
    }

    #[test]
    fn ar8_a_read_in_flight_is_not_started_twice() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let slow: Reader = Arc::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(200));
            one("", 10.0)
        });
        let limits = Limits::new(vec![("e", slow)]);
        limits.refresh_all();
        limits.refresh_all();
        idle(&limits);
        assert_eq!(count.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn ar10_a_hanging_read_is_abandoned_and_the_launch_proceeds() {
        let dir = tempfile::tempdir().unwrap();
        let pipe = dir.path().join("never-written");
        assert!(
            std::process::Command::new("mkfifo")
                .arg(&pipe)
                .status()
                .unwrap()
                .success()
        );
        let _open = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(&pipe)
            .unwrap();
        let out = run(
            OsStr::new("sh"),
            &["-c", "read line < \"$0\"", pipe.to_str().unwrap()],
            "",
            never,
            Duration::from_millis(200),
        );
        assert!(out.is_err());
    }
}
