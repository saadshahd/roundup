use crate::auto_route::Reading;
use std::collections::{HashMap, HashSet};
use std::ffi::OsStr;
use std::io::{Read as _, Write as _};
use std::process::Stdio;
use std::sync::atomic::{AtomicI64, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

pub(crate) const BOUND: Duration = Duration::from_secs(10);
pub(crate) const SLOW_BOUND: Duration = Duration::from_secs(30);

pub(crate) type Groups = Vec<(String, Reading)>;
pub(crate) type Reader = Arc<dyn Fn(i64) -> Result<Groups, String> + Send + Sync>;
pub(crate) type Checker = Arc<dyn Fn() -> Option<bool> + Send + Sync>;

fn is_current(reading: &Reading, now: i64) -> bool {
    if reading.windows.is_empty() {
        reading.headroom.resets_at > now
    } else {
        reading.windows.iter().any(|w| w.resets_at > now)
    }
}

fn kept_windows(
    conn: &rusqlite::Connection,
    engine: &str,
    group: &str,
) -> Vec<crate::auto_route::Window> {
    let Ok(mut stmt) = conn.prepare(
        "SELECT used_pct, resets_at, window_secs FROM engine_reading_windows
         WHERE engine = ?1 AND grp = ?2 ORDER BY window_secs",
    ) else {
        return Vec::new();
    };
    stmt.query_map([engine, group], |row| {
        Ok(crate::auto_route::Window {
            used_pct: row.get(0)?,
            resets_at: row.get(1)?,
            window_secs: row.get(2)?,
        })
    })
    .map(|rows| rows.flatten().collect())
    .unwrap_or_default()
}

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
    let mut child = command.spawn().map_err(|_| "command missing".to_owned())?;
    let mut stdin = child.stdin.take();
    if let Some(pipe) = stdin.as_mut() {
        let _ = pipe.write_all(input.as_bytes());
        let _ = pipe.flush();
    }
    let mut stdout = child.stdout.take().ok_or("unreadable")?;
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
    let status = child.wait().map_err(|_| "unreadable".to_owned())?;
    outcome?;
    if !finished && !status.success() {
        return Err("non-zero exit".to_owned());
    }
    Ok(String::from_utf8_lossy(&seen).into_owned())
}

pub(crate) fn never(_: &str) -> bool {
    false
}

pub(crate) struct Limits {
    readers: Vec<(&'static str, Reader)>,
    checkers: Vec<(&'static str, Checker)>,
    signs: Mutex<HashMap<String, (Option<bool>, i64)>>,
    cache: Mutex<HashMap<(String, String), Reading>>,
    flights: Mutex<HashSet<&'static str>>,
    reasons: Mutex<HashMap<String, String>>,
    kept_in: Mutex<Option<std::path::PathBuf>>,
    clock: AtomicI64,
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
                Arc::new(move |now| crate::claude_code::read_limits(now, SLOW_BOUND)),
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
        let checkers: Vec<(&'static str, Checker)> = vec![
            (
                crate::claude_code::engines()
                    .first()
                    .map_or("claude-code", |own| own.0),
                Arc::new(move || crate::claude_code::signed_in(bound)),
            ),
            (
                crate::codex::engine().0,
                Arc::new(move || crate::codex::signed_in(bound)),
            ),
            (
                crate::agy::engine().0,
                Arc::new(move || crate::agy::signed_in(bound)),
            ),
        ];
        Limits::with_checks(readers, checkers)
    })
}

impl Limits {
    #[cfg(test)]
    pub(crate) fn new(readers: Vec<(&'static str, Reader)>) -> Arc<Self> {
        Self::with_checks(readers, Vec::new())
    }

    pub(crate) fn with_checks(
        readers: Vec<(&'static str, Reader)>,
        checkers: Vec<(&'static str, Checker)>,
    ) -> Arc<Self> {
        Arc::new(Self {
            readers,
            checkers,
            signs: Mutex::default(),
            cache: Mutex::default(),
            flights: Mutex::default(),
            reasons: Mutex::default(),
            kept_in: Mutex::default(),
            clock: AtomicI64::new(i64::MIN),
            landed: Condvar::new(),
        })
    }

    #[cfg(test)]
    pub(crate) fn set_now(&self, now: i64) {
        self.clock.store(now, Ordering::Relaxed);
    }

    pub(crate) fn now(&self) -> i64 {
        match self.clock.load(Ordering::Relaxed) {
            i64::MIN => unix_now(),
            fixed => fixed,
        }
    }

    pub(crate) fn reading(&self, engine: &str, group: &str, none: Reading) -> Reading {
        let now = self.now();
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match cache
            .get(&(engine.to_owned(), group.to_owned()))
            .filter(|kept| is_current(kept, now))
        {
            Some(kept) => {
                if !kept.windows.is_empty() {
                    let mut out =
                        Reading::from_windows(&kept.windows, now, none.headroom.cost_weight);
                    out.read_at = kept.read_at;
                    out
                } else {
                    Reading {
                        headroom: crate::auto_route::QuotaHeadroom {
                            cost_weight: none.headroom.cost_weight,
                            ..kept.headroom
                        },
                        windows: kept.windows.clone(),
                        ..*kept
                    }
                }
            }
            None => none,
        }
    }

    fn note_sign(&self, engine: &str, signed: Option<bool>, now: i64) {
        self.signs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(engine.to_owned(), (signed, now));
    }

    pub(crate) fn signed_in(&self, engine: &str) -> Option<bool> {
        self.signs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(engine)
            .and_then(|(signed, _)| *signed)
    }

    pub(crate) fn check_due(&self, engine: &str, stale_secs: i64) -> bool {
        let now = self.now();
        let signs = self
            .signs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        match signs.get(engine) {
            None => true,
            Some((Some(false), at)) => now - at > stale_secs,
            Some(_) => false,
        }
    }

    pub(crate) fn check_again(&self, engine: &str) {
        self.signs
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .remove(engine);
    }

    pub(crate) fn reads(&self, engine: &str) -> bool {
        self.readers.iter().any(|(id, _)| *id == engine)
    }

    pub(crate) fn settle(&self, engine: &str, read: Result<Groups, String>, now: i64) {
        match read {
            Ok(groups) => {
                if self.checks(engine) {
                    self.note_sign(engine, Some(true), now);
                }
                self.reasons
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(engine);
                let mut cache = self
                    .cache
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner);
                cache.retain(|(own, _), _| own != engine);
                let kept: Vec<String> = groups.iter().map(|(group, _)| group.clone()).collect();
                for (group, reading) in groups {
                    cache.insert((engine.to_owned(), group), reading.read_at(now));
                }
                drop(cache);
                self.save(engine, &kept);
            }
            Err(reason) => {
                if self.reason_changed(engine, &reason) {
                    log::warn!("limits: {engine} was not read: {reason}");
                }
            }
        }
    }

    fn checks(&self, engine: &str) -> bool {
        self.checkers.iter().any(|(id, _)| *id == engine)
    }

    fn reason_changed(&self, engine: &str, reason: &str) -> bool {
        self.reasons
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(engine.to_owned(), reason.to_owned())
            .as_deref()
            != Some(reason)
    }

    pub(crate) fn keep_in(&self, db: &std::path::Path, now: i64) {
        *self
            .kept_in
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner) = Some(db.to_path_buf());
        let Ok(conn) = rusqlite::Connection::open(db) else {
            return;
        };
        let Ok(mut stmt) = conn.prepare(
            "SELECT engine, grp, remaining_pct, resets_at, cost_weight, burn_ratio, window_secs, read_at
             FROM engine_readings WHERE resets_at > ?",
        ) else {
            return;
        };
        let Ok(rows) = stmt.query_map([now], |row| {
            let remaining_pct: f64 = row.get(2)?;
            let resets_at: i64 = row.get(3)?;
            let cost_weight: f64 = row.get(4)?;
            let burn_ratio: f64 = row.get(5)?;
            let window_secs: i64 = row.get(6)?;
            let read_at: i64 = row.get(7)?;
            Ok((
                row.get::<_, String>(0)?,
                row.get::<_, String>(1)?,
                Reading {
                    headroom: crate::auto_route::QuotaHeadroom {
                        remaining_pct,
                        resets_at,
                        cost_weight,
                    },
                    burn_ratio,
                    window_secs,
                    read_at: Some(read_at),
                    windows: vec![crate::auto_route::Window {
                        used_pct: (100.0 - remaining_pct).clamp(0.0, 100.0),
                        resets_at,
                        window_secs,
                    }],
                },
            ))
        }) else {
            return;
        };
        let mut cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let rows: Vec<_> = rows.flatten().collect();
        for (engine, group, mut reading) in rows {
            let windows = kept_windows(&conn, &engine, &group);
            if !windows.is_empty() {
                let read_at = reading.read_at;
                reading = Reading::from_windows(&windows, now, reading.headroom.cost_weight);
                reading.read_at = read_at;
            }
            cache.entry((engine, group)).or_insert(reading);
        }
    }

    fn save(&self, engine: &str, kept: &[String]) {
        let Some(db) = self
            .kept_in
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        else {
            return;
        };
        let Ok(conn) = rusqlite::Connection::open(db) else {
            return;
        };
        if kept.is_empty() {
            let _ = conn.execute("DELETE FROM engine_readings WHERE engine = ?1", [engine]);
        } else {
            let placeholders = vec!["?"; kept.len()].join(", ");
            let sql = format!(
                "DELETE FROM engine_readings WHERE engine = ? AND grp NOT IN ({placeholders})"
            );
            let mut params: Vec<&dyn rusqlite::ToSql> = Vec::with_capacity(1 + kept.len());
            params.push(&engine);
            for group in kept {
                params.push(group);
            }
            let _ = conn.execute(&sql, params.as_slice());
        }
        let _ = conn.execute(
            "DELETE FROM engine_reading_windows WHERE engine = ?1",
            [engine],
        );
        for (group, reading) in self.groups(engine) {
            let Some(read_at) = reading.read_at else {
                continue;
            };
            for window in &reading.windows {
                let _ = conn.execute(
                    "INSERT INTO engine_reading_windows (engine, grp, used_pct, resets_at, window_secs)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    rusqlite::params![
                        engine,
                        group,
                        window.used_pct,
                        window.resets_at,
                        window.window_secs
                    ],
                );
            }
            let _ = conn.execute(
                "INSERT OR REPLACE INTO engine_readings
                 (engine, grp, remaining_pct, resets_at, cost_weight, burn_ratio, window_secs, read_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                rusqlite::params![
                    engine,
                    group,
                    reading.headroom.remaining_pct,
                    reading.headroom.resets_at,
                    reading.headroom.cost_weight,
                    reading.burn_ratio,
                    reading.window_secs,
                    read_at
                ],
            );
        }
    }

    pub(crate) fn groups(&self, engine: &str) -> Vec<(String, Reading)> {
        let now = self.now();
        let cache = self
            .cache
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut kept: Vec<(String, Reading)> = cache
            .iter()
            .filter(|((own, _), reading)| own == engine && is_current(reading, now))
            .map(|((_, group), reading)| (group.clone(), reading.clone()))
            .collect();
        kept.sort_by(|a, b| a.0.cmp(&b.0));
        kept
    }

    pub(crate) fn failed(&self, engine: &str) -> Option<String> {
        self.reasons
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(engine)
            .cloned()
    }

    pub(crate) fn kept_names(&self, engine: &str) -> Vec<(String, i64)> {
        let Some(db) = self
            .kept_in
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .clone()
        else {
            return Vec::new();
        };
        let Ok(conn) = rusqlite::Connection::open(db) else {
            return Vec::new();
        };
        let Ok(mut stmt) = conn
            .prepare("SELECT grp, window_secs FROM engine_readings WHERE engine = ? ORDER BY grp")
        else {
            return Vec::new();
        };
        stmt.query_map([engine], |row| Ok((row.get(0)?, row.get(1)?)))
            .map(|rows| rows.flatten().collect())
            .unwrap_or_default()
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
        self.refresh_in_order(&[engine]);
    }

    pub(crate) fn refresh_all(self: &Arc<Self>) {
        let ids: Vec<_> = self.readers.iter().map(|(id, _)| *id).collect();
        self.refresh_in_order(&ids);
    }

    fn refresh_in_order(self: &Arc<Self>, engines: &[&str]) {
        let started: Vec<_> = engines
            .iter()
            .filter_map(|engine| self.readers.iter().find(|(id, _)| id == engine))
            .filter(|(id, _)| {
                self.flights
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .insert(id)
            })
            .map(|(id, reader)| {
                let checker = self
                    .checkers
                    .iter()
                    .find(|(own, _)| own == id)
                    .map(|(_, checker)| Arc::clone(checker));
                (*id, Arc::clone(reader), checker)
            })
            .collect();
        if started.is_empty() {
            return;
        }
        let me = Arc::clone(self);
        crate::lane::thread("limits-refresh", move || {
            for (id, reader, checker) in started {
                let now = unix_now();
                let signed = checker.as_ref().and_then(|check| check());
                if checker.is_some() {
                    me.note_sign(id, signed, now);
                }
                if signed == Some(false) {
                    me.reasons
                        .lock()
                        .unwrap_or_else(std::sync::PoisonError::into_inner)
                        .remove(id);
                } else {
                    me.settle(id, reader(now), now);
                }
                me.flights
                    .lock()
                    .unwrap_or_else(std::sync::PoisonError::into_inner)
                    .remove(id);
                me.landed.notify_all();
            }
        });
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

    fn fresh(readers: Vec<(&'static str, Reader)>) -> Arc<Limits> {
        let limits = Limits::new(readers);
        limits.set_now(0);
        limits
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
        let limits = fresh(vec![("e", slow)]);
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
        let limits = fresh(vec![("e", Arc::new(|_| Err("down".into())) as Reader)]);
        limits.settle("e", one("", 40.0), 111);
        limits.settle("e", Err("hung".into()), 222);
        let kept = limits.reading("e", "", Reading::unknown(1.0));
        assert_eq!(kept.read_at, Some(111));
        assert!((kept.headroom.remaining_pct - 60.0).abs() < 1e-9);
    }

    #[test]
    fn ar8_a_missing_command_reads_as_no_reading_and_starts_still_work() {
        let limits = fresh(vec![(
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
        let limits = fresh(vec![("e", slow)]);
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

    fn kept(dir: &std::path::Path) -> std::path::PathBuf {
        let path = dir.join("agents.db");
        crate::rail::Rail::open(&path).unwrap();
        path
    }

    #[test]
    fn ar13d_a_restart_with_a_failing_read_keeps_the_last_good_reading_and_its_time() {
        let dir = tempfile::tempdir().unwrap();
        let path = kept(dir.path());
        let first = fresh(Vec::new());
        first.keep_in(&path, 0);
        first.settle("e", one("", 40.0), 111);
        let second = fresh(Vec::new());
        second.keep_in(&path, 0);
        second.settle("e", Err("no answer within 30s".into()), 222);
        let seen = second.reading("e", "", Reading::unknown(1.0));
        assert_eq!(seen.read_at, Some(111));
        assert!((seen.headroom.remaining_pct - 60.0).abs() < 1e-9);
    }

    #[test]
    fn ar13f_a_cached_reading_past_its_reset_is_not_current_while_reads_keep_failing() {
        let limits = fresh(Vec::new());
        limits.settle("e", one("", 40.0), 111);
        limits.set_now(1001);
        limits.settle("e", Err("down".into()), 1001);
        assert_eq!(limits.reading("e", "", Reading::unknown(1.0)).read_at, None);
        assert!(limits.groups("e").is_empty());
    }

    #[test]
    fn ar13f_a_cached_reading_before_its_reset_is_still_current() {
        let limits = fresh(Vec::new());
        limits.settle("e", one("", 40.0), 111);
        limits.set_now(999);
        limits.settle("e", Err("down".into()), 999);
        assert_eq!(
            limits.reading("e", "", Reading::unknown(1.0)).read_at,
            Some(111)
        );
        assert_eq!(limits.groups("e").len(), 1);
    }

    #[test]
    fn ar13d_a_saved_reading_whose_window_has_reset_is_not_current() {
        let dir = tempfile::tempdir().unwrap();
        let path = kept(dir.path());
        let first = fresh(Vec::new());
        first.keep_in(&path, 0);
        first.settle("e", one("", 40.0), 111);
        let second = fresh(Vec::new());
        second.keep_in(&path, 1001);
        assert_eq!(second.reading("e", "", Reading::unknown(1.0)).read_at, None);
    }

    #[test]
    fn ar13d_a_failed_read_does_not_overwrite_a_good_reading() {
        let dir = tempfile::tempdir().unwrap();
        let path = kept(dir.path());
        let first = fresh(Vec::new());
        first.keep_in(&path, 0);
        first.settle("e", one("", 40.0), 111);
        first.settle("e", Err("no weekly line".into()), 222);
        let second = fresh(Vec::new());
        second.keep_in(&path, 0);
        assert_eq!(
            second.reading("e", "", Reading::unknown(1.0)).read_at,
            Some(111)
        );
    }

    #[test]
    fn ar13d_each_engine_keeps_its_own_reading() {
        let dir = tempfile::tempdir().unwrap();
        let path = kept(dir.path());
        let first = fresh(Vec::new());
        first.keep_in(&path, 0);
        first.settle("a", one("", 10.0), 1);
        first.settle("b", one("", 70.0), 2);
        let second = fresh(Vec::new());
        second.keep_in(&path, 0);
        assert_eq!(
            second.reading("a", "", Reading::unknown(1.0)).read_at,
            Some(1)
        );
        assert_eq!(
            second.reading("b", "", Reading::unknown(1.0)).read_at,
            Some(2)
        );
    }

    static LINES: Mutex<Vec<(log::Level, String)>> = Mutex::new(Vec::new());

    struct Capture;

    impl log::Log for Capture {
        fn enabled(&self, _: &log::Metadata<'_>) -> bool {
            true
        }
        fn log(&self, record: &log::Record) {
            LINES
                .lock()
                .unwrap()
                .push((record.level(), record.args().to_string()));
        }
        fn flush(&self) {}
    }

    fn lines_of(engine: &str) -> Vec<(log::Level, String)> {
        let _ = log::set_logger(&Capture);
        log::set_max_level(log::LevelFilter::Info);
        LINES
            .lock()
            .unwrap()
            .iter()
            .filter(|(_, line)| line.contains(engine))
            .cloned()
            .collect()
    }

    #[test]
    fn ar13e_a_failed_read_writes_its_engine_and_reason_at_warn() {
        let _ = log::set_logger(&Capture);
        log::set_max_level(log::LevelFilter::Info);
        let limits = fresh(Vec::new());
        limits.settle("ar13e-warn", Err("no weekly line".into()), 1);
        assert_eq!(
            lines_of("ar13e-warn"),
            [(
                log::Level::Warn,
                "limits: ar13e-warn was not read: no weekly line".to_owned()
            )]
        );
    }

    #[test]
    fn ar13e_the_same_reason_twice_writes_one_line() {
        let _ = log::set_logger(&Capture);
        log::set_max_level(log::LevelFilter::Info);
        let limits = fresh(Vec::new());
        limits.settle("ar13e-twice", Err("unreadable".into()), 1);
        limits.settle("ar13e-twice", Err("unreadable".into()), 2);
        assert_eq!(lines_of("ar13e-twice").len(), 1);
        limits.settle("ar13e-twice", one("", 1.0), 3);
        limits.settle("ar13e-twice", Err("unreadable".into()), 4);
        assert_eq!(lines_of("ar13e-twice").len(), 2);
    }

    #[test]
    fn ar13e_a_changed_reason_writes_a_new_line() {
        let _ = log::set_logger(&Capture);
        log::set_max_level(log::LevelFilter::Info);
        let limits = fresh(Vec::new());
        limits.settle("ar13e-change", Err("no weekly line".into()), 1);
        limits.settle("ar13e-change", Err("unreadable".into()), 2);
        let lines = lines_of("ar13e-change");
        assert_eq!(lines.len(), 2);
        assert!(lines[1].1.ends_with("unreadable"));
    }

    #[test]
    fn ar13e_the_line_holds_no_output_text_or_account_detail() {
        let _ = log::set_logger(&Capture);
        log::set_max_level(log::LevelFilter::Info);
        let limits = fresh(Vec::new());
        limits.settle("ar13e-quiet", Err("unreadable".into()), 1);
        let lines = lines_of("ar13e-quiet");
        assert_eq!(lines[0].1, "limits: ar13e-quiet was not read: unreadable");
    }

    #[test]
    fn ar13c_a_failed_read_is_not_retried_before_the_next_refresh() {
        let count = Arc::new(AtomicUsize::new(0));
        let seen = Arc::clone(&count);
        let failing: Reader = Arc::new(move |_| {
            seen.fetch_add(1, Ordering::SeqCst);
            Err("no weekly line".into())
        });
        let limits = fresh(vec![("e", failing)]);
        limits.refresh("e");
        idle(&limits);
        std::thread::sleep(Duration::from_millis(200));
        assert_eq!(count.load(Ordering::SeqCst), 1);
        assert!(limits.failed("e").is_some());
        limits.refresh("e");
        idle(&limits);
        assert_eq!(count.load(Ordering::SeqCst), 2);
    }

    #[test]
    fn ar13b_two_reads_of_one_engine_never_overlap() {
        let live = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let (l, m) = (Arc::clone(&live), Arc::clone(&most));
        let slow: Reader = Arc::new(move |_| {
            m.fetch_max(l.fetch_add(1, Ordering::SeqCst) + 1, Ordering::SeqCst);
            std::thread::sleep(Duration::from_millis(100));
            l.fetch_sub(1, Ordering::SeqCst);
            one("", 10.0)
        });
        let limits = fresh(vec![("e", slow)]);
        for _ in 0..4 {
            limits.refresh("e");
        }
        idle(&limits);
        limits.refresh("e");
        idle(&limits);
        assert_eq!(most.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn egp3_the_next_good_read_clears_the_cause() {
        let limits = Limits::new(Vec::new());
        limits.settle("e", Err("non-zero exit".to_owned()), 10);
        assert_eq!(limits.failed("e").as_deref(), Some("non-zero exit"));
        limits.settle("e", one("", 10.0), 20);
        assert_eq!(limits.failed("e"), None);
    }

    #[test]
    fn egp5_the_saved_reading_names_the_limits_first() {
        let dir = tempfile::tempdir().unwrap();
        let path = kept(dir.path());
        let first = fresh(Vec::new());
        first.keep_in(&path, 0);
        first.settle("e", one("Gemini Models", 40.0), 111);
        let later = Limits::new(Vec::new());
        later.keep_in(&path, 1_000_000);
        assert!(later.groups("e").is_empty());
        assert_eq!(
            later.kept_names("e"),
            vec![("Gemini Models".to_owned(), 500)]
        );
    }

    #[test]
    fn ar8_settle_removes_stale_group_keys() {
        let dir = tempfile::tempdir().unwrap();
        let path = kept(dir.path());
        let limits = fresh(Vec::new());
        limits.keep_in(&path, 0);
        limits.settle(
            "e",
            Ok(vec![
                ("old".to_owned(), reading(20.0)),
                ("keep".to_owned(), reading(30.0)),
            ]),
            10,
        );
        limits.settle("e", one("keep", 10.0), 20);
        assert_eq!(limits.groups("e").len(), 1);
        assert_eq!(limits.groups("e")[0].0, "keep");
        assert_eq!(limits.kept_names("e"), vec![("keep".to_owned(), 500)]);
    }
}
