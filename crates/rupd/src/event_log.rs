#![allow(clippy::disallowed_methods)]
use std::collections::VecDeque;

use bytes::Bytes;
use parking_lot::Mutex;
#[cfg(test)]
use std::path::Path;

use contracts::Event;
use rpc::{EVENT_WINDOW, EventLog, RpcError};
use rusqlite::{Connection, params};

const PRUNE_SLACK: u64 = 1_000;

struct Kept {
    ring: VecDeque<(u64, Bytes)>,
    retired: Vec<u64>,
    unwritten: Vec<(u64, Bytes)>,
    highest: u64,
}

pub(crate) struct SqliteLog {
    kept: Mutex<Kept>,
    db: Mutex<Connection>,
}

impl SqliteLog {
    #[cfg(test)]
    fn open(dir: &Path) -> rusqlite::Result<Self> {
        Self::from_connection(Connection::open(dir.join("project.db"))?)
    }

    pub(crate) fn from_connection(db: Connection) -> rusqlite::Result<Self> {
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        let mut retired = Vec::new();
        let ring = db
            .prepare(
                "SELECT id, event FROM (SELECT id, event FROM events ORDER BY id DESC LIMIT ?1)
                 ORDER BY id",
            )?
            .query_map(params![EVENT_WINDOW as i64], |row| {
                let (seq, json) = (row.get::<_, i64>(0)? as u64, row.get::<_, String>(1)?);
                if json.contains(RETIRED) {
                    retired.push(seq);
                }
                Ok((seq, Bytes::from(json)))
            })?
            .collect::<rusqlite::Result<VecDeque<_>>>()?;
        let given: i64 = db.query_row(
            "SELECT COALESCE((SELECT seq FROM sqlite_sequence WHERE name = 'events'), 0)",
            [],
            |row| row.get(0),
        )?;
        let highest = (given as u64).max(ring.back().map_or(0, |(seq, _)| *seq));
        Ok(Self {
            kept: Mutex::new(Kept {
                ring,
                retired,
                unwritten: Vec::new(),
                highest,
            }),
            db: Mutex::new(db),
        })
    }
}

impl SqliteLog {
    fn write(&self) -> Result<(), RpcError> {
        let db = self.db.lock();
        let mut kept = self.kept.lock();
        if kept.unwritten.is_empty() {
            return Ok(());
        }
        let batch = std::mem::take(&mut kept.unwritten);
        drop(kept);
        let written = (|| -> rusqlite::Result<()> {
            let tx = db.unchecked_transaction()?;
            {
                let mut insert =
                    tx.prepare_cached("INSERT INTO events(id, event) VALUES (?1, ?2)")?;
                for (seq, json) in &batch {
                    insert.execute(params![
                        *seq as i64,
                        std::str::from_utf8(json).unwrap_or("")
                    ])?;
                }
            }
            let (first, newest) = (
                batch.first().map_or(0, |(seq, _)| *seq),
                batch.last().map_or(0, |(seq, _)| *seq),
            );
            if newest / PRUNE_SLACK != first.saturating_sub(1) / PRUNE_SLACK
                && newest > EVENT_WINDOW
            {
                tx.execute(
                    "DELETE FROM events WHERE id <= ?1",
                    params![(newest - EVENT_WINDOW) as i64],
                )?;
            }
            tx.commit()
        })();
        if let Err(err) = written {
            let mut kept = self.kept.lock();
            let later = std::mem::replace(&mut kept.unwritten, batch);
            kept.unwritten.extend(later);
            let excess = kept.unwritten.len().saturating_sub(EVENT_WINDOW as usize);
            if excess > 0 {
                let dropped: Vec<u64> =
                    kept.unwritten.drain(..excess).map(|(seq, _)| seq).collect();
                if let (Some(first), Some(last)) = (dropped.first(), dropped.last()) {
                    log::warn!(
                        "event log write keeps failing; dropped unwritten Events {first}..={last} ({excess} Events)"
                    );
                }
            }
            return Err(RpcError::internal(err));
        }
        Ok(())
    }
}

impl Drop for SqliteLog {
    fn drop(&mut self) {
        if let Err(err) = self.write() {
            log::warn!("event log not written on close: {}", err.message);
        }
    }
}

impl EventLog for SqliteLog {
    fn append(&self, event: &Event) -> Result<u64, RpcError> {
        let seq = event.seq.unwrap_or_else(|| self.kept.lock().highest + 1);
        let numbered = Event {
            seq: Some(seq),
            ..event.clone()
        };
        let json = serde_json::to_vec(&numbered).map_err(RpcError::internal)?;
        self.append_encoded(&numbered, &Bytes::from(json))
    }

    fn append_encoded(&self, event: &Event, json: &Bytes) -> Result<u64, RpcError> {
        let mut kept = self.kept.lock();
        let seq = event.seq.unwrap_or(kept.highest + 1);
        kept.highest = seq;
        if kept.ring.len() as u64 >= EVENT_WINDOW {
            kept.ring.pop_front();
        }
        kept.ring.push_back((seq, json.clone()));
        kept.unwritten.push((seq, json.clone()));
        Ok(seq)
    }

    fn flush(&self) -> Result<(), RpcError> {
        self.write()
    }

    fn read(&self, after: u64, limit: usize) -> Result<Vec<(u64, Bytes)>, RpcError> {
        let kept = self.kept.lock();
        let start = kept.ring.partition_point(|(seq, _)| *seq <= after);
        Ok(kept
            .ring
            .iter()
            .skip(start)
            .filter(|(seq, _)| kept.retired.binary_search(seq).is_err())
            .take(limit)
            .cloned()
            .collect())
    }

    fn bounds(&self) -> Result<(u64, u64), RpcError> {
        let kept = self.kept.lock();
        Ok(match kept.ring.front() {
            Some((oldest, _)) => (*oldest, kept.highest),
            None => (kept.highest + 1, kept.highest),
        })
    }
}

const RETIRED: &str = r#""name":"reaction.changed""#;

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::{Actor, EventData};
    use rpc::{Bus, code};
    use std::sync::Arc;

    #[test]
    fn r3696c_migration_keeps_the_wal_open_for_the_event_log() {
        let dir = storage::fixture().unwrap();
        let _opened = storage::connect(dir.path()).unwrap();
        assert!(dir.path().join("project.db-wal").exists());
    }

    fn open(dir: &Path) -> Bus {
        Bus::with_log(Arc::new(SqliteLog::open(dir).unwrap()))
    }

    fn project() -> tempfile::TempDir {
        storage::fixture().unwrap()
    }

    #[tokio::test]
    async fn d10_every_event_but_terminal_output_is_saved_and_numbered() {
        let dir = project();
        let bus = open(dir.path());
        let mut live = bus.subscribe();
        bus.emit(Actor::user(), EventData::DeliverableChanged);
        bus.emit(
            Actor::daemon(),
            EventData::AgentCompleted(contracts::event::Completion {
                maker: "7".into(),
                attempt: "2".into(),
                turn: "completed-turn".into(),
            }),
        );

        let seen: Vec<_> = (0..2).map(|_| live.try_recv().unwrap().seq).collect();
        assert_eq!(seen, [Some(1), Some(2)]);
        let saved: Vec<Event> = SqliteLog::open(dir.path())
            .unwrap()
            .read(0, 10)
            .unwrap()
            .iter()
            .map(|(_, json)| serde_json::from_slice(json).unwrap())
            .collect();
        assert_eq!(
            saved.iter().map(|e| e.seq).collect::<Vec<_>>(),
            [Some(1), Some(2)]
        );
        assert!(matches!(saved[0].data, EventData::DeliverableChanged));
        let EventData::AgentCompleted(completion) = &saved[1].data else {
            panic!("completion survived reopen")
        };
        assert_eq!(
            (&*completion.maker, &*completion.attempt, &*completion.turn),
            ("7", "2", "completed-turn")
        );
    }

    fn load_event(id: usize) -> EventData {
        EventData::AgentResourcesChanged(contracts::project::ResourcesChangedEvent {
            id: id.to_string(),
            load: None,
        })
    }

    #[tokio::test]
    async fn dl11566a_resources_changed_is_sent_and_not_saved() {
        let dir = project();
        let bus = open(dir.path());
        let mut live = bus.subscribe();
        bus.emit(Actor::user(), EventData::RailChanged);
        for id in 0..1_000 {
            bus.emit(Actor::daemon(), load_event(id));
        }
        bus.emit(Actor::user(), EventData::RailChanged);

        let mut ids = Vec::new();
        let mut numbered = Vec::new();
        for _ in 0..1_002 {
            let event = live.try_recv().unwrap();
            match event.data {
                EventData::AgentResourcesChanged(load) => ids.push(load.id),
                _ => numbered.push(event.seq),
            }
        }
        assert_eq!(ids, (0..1_000).map(|id| id.to_string()).collect::<Vec<_>>());
        assert_eq!(numbered, [Some(1), Some(2)]);
        let log = SqliteLog::open(dir.path()).unwrap();
        assert_eq!(log.bounds().unwrap(), (1, 2));
        assert_eq!(log.read(0, 10_000).unwrap().len(), 2);
    }

    #[tokio::test]
    async fn dl11566a_other_events_are_still_saved_and_numbered() {
        let dir = project();
        let bus = open(dir.path());
        bus.emit(Actor::user(), EventData::DeliverableChanged);
        bus.emit(Actor::daemon(), load_event(1));
        bus.emit(Actor::user(), EventData::RailChanged);
        let saved = SqliteLog::open(dir.path()).unwrap().read(0, 10).unwrap();
        assert_eq!(
            saved.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
            [1, 2]
        );
    }

    #[test]
    fn d10_numbers_never_repeat_across_a_reopen() {
        let dir = project();
        let first = open(dir.path());
        for _ in 0..3 {
            first.emit(Actor::user(), EventData::RailChanged);
        }
        drop(first);

        let reopened = open(dir.path());
        reopened.emit(Actor::user(), EventData::RailChanged);
        let (_, highest) = SqliteLog::open(dir.path()).unwrap().bounds().unwrap();
        assert_eq!(highest, 4);
    }

    struct PausedBounds {
        log: SqliteLog,
        pause: Mutex<Option<(std::sync::mpsc::Sender<()>, std::sync::mpsc::Receiver<()>)>>,
        bounds_read: std::sync::atomic::AtomicUsize,
        first_read_bounds: Mutex<Option<usize>>,
    }

    impl EventLog for PausedBounds {
        fn append(&self, event: &Event) -> Result<u64, RpcError> {
            self.log.append(event)
        }
        fn read(&self, after: u64, limit: usize) -> Result<Vec<(u64, Bytes)>, RpcError> {
            self.first_read_bounds
                .lock()
                .get_or_insert_with(|| self.bounds_read.load(std::sync::atomic::Ordering::SeqCst));
            self.log.read(after, limit)
        }
        fn bounds(&self) -> Result<(u64, u64), RpcError> {
            let bounds = self.log.bounds()?;
            self.bounds_read
                .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
            if let Some((entered, release)) = self.pause.lock().take() {
                entered.send(()).unwrap();
                release
                    .recv_timeout(std::time::Duration::from_secs(5))
                    .unwrap();
            }
            Ok(bounds)
        }
    }

    fn prune_at_bounds(dir: &Path) -> (Bus, Arc<PausedBounds>, std::thread::JoinHandle<()>) {
        let (entered, waiting) = std::sync::mpsc::channel();
        let (release, released) = std::sync::mpsc::channel();
        let log = Arc::new(PausedBounds {
            log: SqliteLog::open(dir).unwrap(),
            pause: Mutex::new(Some((entered, released))),
            bounds_read: Default::default(),
            first_read_bounds: Mutex::new(None),
        });
        let bus = Bus::with_log(log.clone());
        let writer_bus = bus.clone();
        let writer = std::thread::spawn(move || {
            waiting
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            let (attempt, attempted) = std::sync::mpsc::channel();
            let (done, completed) = std::sync::mpsc::channel();
            let append = std::thread::spawn(move || {
                attempt.send(()).unwrap();
                writer_bus.emit(Actor::user(), EventData::RailChanged);
                done.send(()).unwrap();
            });
            attempted
                .recv_timeout(std::time::Duration::from_secs(5))
                .unwrap();
            let blocked = completed
                .recv_timeout(std::time::Duration::from_millis(50))
                .is_err();
            release.send(()).unwrap();
            append.join().unwrap();
            assert!(blocked, "append passed bounds before replay was captured");
        });
        (bus, log, writer)
    }

    #[tokio::test]
    async fn d11_a_subscribe_for_every_kept_event_never_expires() {
        let dir = project();
        let daemon = crate::test_daemon(dir.path()).unwrap();
        let bus = &daemon.bus;
        for _ in 0..EVENT_WINDOW + 5 {
            bus.emit(Actor::user(), EventData::RailChanged);
        }
        let (bus, _log, writer) = prune_at_bounds(dir.path());
        let mut daemon = daemon;
        daemon.bus = bus;
        let bus = &daemon.bus;
        let (events, mut replay) = tokio::sync::mpsc::unbounded_channel();
        let mut conn = crate::Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor: Actor::user(),
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        let answer = daemon
            .dispatch(
                &mut conn,
                r#"{"jsonrpc":"2.0","id":1,"method":"events.subscribe","params":{"kept":true}}"#,
                None,
            )
            .await
            .unwrap()
            .into_value()
            .unwrap();
        assert!(answer.get("error").is_none(), "{answer}");
        let first = answer["result"]["head"].as_u64().unwrap() - EVENT_WINDOW + 1;
        writer.join().unwrap();
        bus.emit(Actor::user(), EventData::RailChanged);
        let end = bus.subscribe_after(Default::default()).unwrap().head();
        tokio::time::timeout(std::time::Duration::from_secs(5), async {
            for expected in first..=end {
                let event = replay.recv().await.unwrap().into_value().unwrap();
                assert_eq!(event["params"]["seq"], expected);
            }
        })
        .await
        .expect("the complete kept replay and live Events arrive");
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), replay.recv())
                .await
                .is_err()
        );
    }

    #[tokio::test]
    async fn d11_kept_with_after_fails_invalid_params() {
        let dir = project();
        let daemon = crate::test_daemon(dir.path()).unwrap();
        daemon.bus.emit(Actor::user(), EventData::RailChanged);
        let (events, mut received) = tokio::sync::mpsc::unbounded_channel();
        let mut conn = crate::Conn {
            attested: false,
            settings_granted: false,
            guest: None,
            actor: Actor::user(),
            peer: None,
            peer_key: None,
            events,
            output: None,
        };
        let answer = daemon.dispatch(&mut conn,
            r#"{"jsonrpc":"2.0","id":1,"method":"events.subscribe","params":{"kept":true,"after":0}}"#,
            None,
        ).await.unwrap().into_value().unwrap();
        assert_eq!(answer["error"]["code"], code::INVALID_PARAMS);
        daemon.bus.emit(Actor::user(), EventData::RailChanged);
        assert!(
            tokio::time::timeout(std::time::Duration::from_millis(50), received.recv())
                .await
                .is_err()
        );
    }

    fn mixed(bus: &Bus, count: u64) {
        for n in 0..count {
            let data = match n % 3 {
                0 => EventData::RailChanged,
                1 => EventData::ConfigChanged,
                _ => EventData::PhoneChanged,
            };
            bus.emit(Actor::user(), data);
        }
    }

    fn names(list: &[&str]) -> Option<Vec<String>> {
        Some(list.iter().map(|name| (*name).to_owned()).collect())
    }

    async fn take(sub: &mut rpc::Subscription, count: usize) -> Vec<(u64, String)> {
        let mut out = Vec::new();
        for _ in 0..count {
            let event = tokio::time::timeout(std::time::Duration::from_secs(5), sub.next())
                .await
                .unwrap()
                .unwrap();
            let json = serde_json::to_value(&event).unwrap();
            out.push((
                event.seq.unwrap(),
                json["name"].as_str().unwrap().to_owned(),
            ));
        }
        out
    }

    #[tokio::test]
    async fn ern11665a_replay_holds_only_the_listed_names() {
        let dir = project();
        let bus = open(dir.path());
        mixed(&bus, 50);
        let mut sub = bus
            .subscribe_after(contracts::SubscribeParams {
                after: None,
                kept: true,
                names: names(&["rail.changed", "config.changed"]),
            })
            .unwrap();
        assert_eq!(sub.head(), 50);
        let want: Vec<u64> = (1..=50).filter(|n| (n - 1) % 3 != 2).collect();
        let got = take(&mut sub, want.len()).await;
        assert_eq!(got.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(), want);
        assert!(got.iter().all(|(_, name)| name != "phone.changed"));
        bus.emit(Actor::user(), EventData::PhoneChanged);
        assert_eq!(take(&mut sub, 1).await[0].0, 51);
    }

    #[tokio::test]
    async fn ern11665a_names_with_after_resumes_filtered_and_head_is_unchanged() {
        let dir = project();
        let bus = open(dir.path());
        mixed(&bus, 50);
        let mut sub = bus
            .subscribe_after(contracts::SubscribeParams {
                after: Some(30),
                kept: false,
                names: names(&["rail.changed"]),
            })
            .unwrap();
        assert_eq!(sub.head(), 50);
        let want: Vec<u64> = (31..=50).filter(|n| (n - 1) % 3 == 0).collect();
        let got = take(&mut sub, want.len()).await;
        assert_eq!(got.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(), want);
        bus.emit(Actor::user(), EventData::ConfigChanged);
        assert_eq!(
            take(&mut sub, 1).await[0],
            (51, "config.changed".to_owned())
        );

        let mut live = bus
            .subscribe_after(contracts::SubscribeParams {
                after: None,
                kept: false,
                names: names(&["rail.changed"]),
            })
            .unwrap();
        bus.emit(Actor::user(), EventData::PhoneChanged);
        assert_eq!(take(&mut live, 1).await[0].0, 52);
        let mut none = bus
            .subscribe_after(contracts::SubscribeParams {
                after: None,
                kept: true,
                names: Some(Vec::new()),
            })
            .unwrap();
        bus.emit(Actor::user(), EventData::PhoneChanged);
        assert_eq!(take(&mut none, 1).await[0].0, 53);
    }

    #[test]
    fn ern11665a_an_unknown_name_fails_invalid_params_and_sends_nothing() {
        let dir = project();
        let bus = open(dir.path());
        mixed(&bus, 3);
        let err = bus
            .subscribe_after(contracts::SubscribeParams {
                after: None,
                kept: true,
                names: names(&["rail.changed", "no.such"]),
            })
            .err()
            .unwrap();
        assert_eq!(err.code, code::INVALID_PARAMS);
        assert!(err.message.contains("no.such"), "{}", err.message);
    }

    #[tokio::test]
    async fn ern11665a_no_names_replays_every_kind() {
        let dir = project();
        let bus = open(dir.path());
        mixed(&bus, 9);
        let mut sub = bus
            .subscribe_after(contracts::SubscribeParams {
                after: None,
                kept: true,
                names: None,
            })
            .unwrap();
        let got = take(&mut sub, 9).await;
        assert_eq!(
            got.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
            (1..=9).collect::<Vec<_>>()
        );
    }

    fn listed_event(n: u64) -> EventData {
        let message = || {
            Box::new(contracts::message::Message {
                id: 1,
                from: Actor::user(),
                to: "1".into(),
                kind: contracts::message::MessageKind::Note,
                body: String::new(),
                reply_to: None,
                status: contracts::message::MessageStatus::Delivered,
                reason: None,
                waiting: None,
                resent: false,
                at: 0,
            })
        };
        match n % 3 {
            0 => EventData::MessageDelivered(message()),
            1 => EventData::MessageDropped(message()),
            _ => EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
                ended: false,
                end: None,
                id: "1".into(),
                attempt: contracts::agent::Ordinal::first(),
                status_revision: contracts::agent::Ordinal::first(),
                status: contracts::common::Status {
                    kind: contracts::common::Kind::Error,
                    label: String::new(),
                    since: 0,
                    finished: "0".into(),
                    waiting: None,
                },
            })),
        }
    }

    #[tokio::test]
    async fn ern11665d_a_named_replay_counts_only_the_listed_kinds() {
        let dir = project();
        let bus = open(dir.path());
        for n in 0..EVENT_WINDOW {
            if n % 25 == 0 {
                bus.emit(Actor::user(), listed_event(n / 25));
            } else {
                bus.emit(Actor::user(), EventData::PhoneChanged);
            }
        }
        let count = |names: Option<Vec<String>>| {
            let mut sub = bus
                .subscribe_after(contracts::SubscribeParams {
                    after: None,
                    kept: true,
                    names,
                })
                .unwrap();
            let head = sub.head();
            async move {
                let mut seen = 0;
                while seen < head {
                    let Ok(Some(event)) =
                        tokio::time::timeout(std::time::Duration::from_millis(200), sub.next())
                            .await
                    else {
                        break;
                    };
                    seen += 1;
                    let _ = event;
                }
                seen
            }
        };
        let before = count(None).await;
        let after = count(names(&[
            "agent.status",
            "message.delivered",
            "message.dropped",
        ]))
        .await;
        assert_eq!((before, after), (10_000, 400));
    }

    #[test]
    fn d10_the_table_keeps_the_window_and_is_trimmed_once_per_slack() {
        let dir = project();
        let bus = open(dir.path());
        let rows = || -> (u64, u64) {
            let db = Connection::open(dir.path().join("project.db")).unwrap();
            db.query_row("SELECT COUNT(*), MIN(id) FROM events", [], |row| {
                Ok((row.get::<_, i64>(0)? as u64, row.get::<_, i64>(1)? as u64))
            })
            .unwrap()
        };
        for _ in 0..EVENT_WINDOW + PRUNE_SLACK - 1 {
            bus.emit(Actor::user(), EventData::RailChanged);
        }
        assert_eq!(
            rows(),
            (EVENT_WINDOW + PRUNE_SLACK - 1, 1),
            "nothing trimmed yet"
        );
        bus.emit(Actor::user(), EventData::RailChanged);
        assert_eq!(
            rows(),
            (EVENT_WINDOW, PRUNE_SLACK + 1),
            "the slack boundary trims to the window"
        );
    }

    #[test]
    fn d11_an_after_older_than_the_window_names_the_oldest_kept() {
        let dir = project();
        let bus = open(dir.path());
        let total = EVENT_WINDOW + 5;
        for _ in 0..total {
            bus.emit(Actor::user(), EventData::RailChanged);
        }
        let (oldest, highest) = SqliteLog::open(dir.path()).unwrap().bounds().unwrap();
        assert_eq!((oldest, highest), (6, total));

        let expired = bus
            .subscribe_after(contracts::SubscribeParams {
                after: Some(oldest - 2),
                kept: false,
                names: None,
            })
            .err()
            .unwrap();
        assert_eq!(expired.code, code::EVENTS_EXPIRED);
        assert_eq!(
            expired.data,
            Some(contracts::RpcErrorData::EventsExpired { oldest: 6 })
        );
        let saved = bus.saved_after(oldest - 2).unwrap_err();
        assert_eq!(saved.code, code::EVENTS_EXPIRED);
        assert_eq!(saved.data, expired.data);
        for error in [expired, saved] {
            let wire = serde_json::to_value(&error).unwrap();
            assert_eq!(
                wire["data"],
                serde_json::json!({"kind":"events-expired", "oldest":6})
            );
            assert!(!error.message.is_empty());
        }
        assert!(
            bus.subscribe_after(contracts::SubscribeParams {
                after: Some(oldest - 1),
                kept: false,
                names: None
            })
            .is_ok()
        );
        let ahead = bus
            .subscribe_after(contracts::SubscribeParams {
                after: Some(highest + 1),
                kept: false,
                names: None,
            })
            .err()
            .unwrap();
        assert_eq!(ahead.code, code::INVALID_PARAMS);
    }

    static DELETES: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

    fn count_deletes(event: rusqlite::trace::TraceEvent<'_>) {
        if let rusqlite::trace::TraceEvent::Stmt(_, sql) = event
            && sql.trim_start().starts_with("DELETE")
        {
            DELETES.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        }
    }

    #[test]
    fn evp8930c_a_long_run_issues_no_per_event_delete() {
        let dir = project();
        let log = Arc::new(SqliteLog::open(dir.path()).unwrap());
        log.db.lock().trace_v2(
            rusqlite::trace::TraceEventCodes::SQLITE_TRACE_STMT,
            Some(count_deletes),
        );
        let bus = Bus::with_log(log.clone());
        let total = 100_000;
        for _ in 0..total {
            bus.emit(Actor::user(), EventData::RailChanged);
        }
        let batches = (total / PRUNE_SLACK) as usize + 1;
        let deletes = DELETES.load(std::sync::atomic::Ordering::SeqCst);
        assert!(deletes < batches, "{deletes} deletes for {batches} batches");
        let (oldest, highest) = log.bounds().unwrap();
        assert_eq!((oldest, highest), (total - EVENT_WINDOW + 1, total));
        assert_eq!(log.read(0, usize::MAX).unwrap().len() as u64, EVENT_WINDOW);
    }

    #[test]
    fn evp8930d_every_accepted_event_survives_a_reopen() {
        let dir = project();
        let total = PRUNE_SLACK * 2 + 17;
        let first = open(dir.path());
        for _ in 0..total {
            first.emit(Actor::user(), EventData::RailChanged);
        }
        drop(first);
        let saved = SqliteLog::open(dir.path())
            .unwrap()
            .read(0, usize::MAX)
            .unwrap();
        assert_eq!(
            saved.iter().map(|(seq, _)| *seq).collect::<Vec<_>>(),
            (1..=total).collect::<Vec<_>>()
        );
    }

    #[test]
    fn evp8930e_a_failed_write_is_retried_in_order_and_bounded() {
        let dir = project();
        let log = SqliteLog::open(dir.path()).unwrap();
        let fault = |on: bool| {
            let (from, to) = if on {
                ("events", "events_off")
            } else {
                ("events_off", "events")
            };
            log.db
                .lock()
                .execute_batch(&format!("ALTER TABLE {from} RENAME TO {to}"))
                .unwrap();
        };
        let emit = |n: u64| {
            for _ in 0..n {
                log.append(&Event {
                    seq: None,
                    actor: Actor::user(),
                    data: EventData::RailChanged,
                })
                .unwrap();
            }
        };
        let read_back = || {
            SqliteLog::open(dir.path())
                .unwrap()
                .read(0, usize::MAX)
                .unwrap()
                .iter()
                .map(|(seq, _)| *seq)
                .collect::<Vec<_>>()
        };

        fault(true);
        emit(5);
        assert!(log.flush().is_err());
        assert_eq!(log.kept.lock().unwritten.len(), 5);
        emit(3);
        assert!(log.flush().is_err());
        fault(false);
        log.flush().unwrap();
        assert_eq!(read_back(), (1..=8).collect::<Vec<_>>());

        fault(true);
        let more = EVENT_WINDOW + 10;
        emit(more);
        assert!(log.flush().is_err());
        fault(false);
        log.flush().unwrap();
        let saved = read_back();
        let last = 8 + more;
        assert_eq!(
            saved[saved.len() - EVENT_WINDOW as usize..],
            (last - EVENT_WINDOW + 1..=last).collect::<Vec<_>>()
        );
        assert_eq!(*saved.last().unwrap(), last);
    }

    #[test]
    fn evp8930a_allocations_per_event_do_not_grow_with_subscribers() {
        fn frames_for(subscribers: usize) -> (usize, Vec<String>) {
            let dir = project();
            let daemon = crate::test_daemon(dir.path()).unwrap();
            let runtime = tokio::runtime::Builder::new_current_thread()
                .build()
                .unwrap();
            let mut received = Vec::new();
            runtime.block_on(async {
                for _ in 0..subscribers {
                    let (events, frames) = tokio::sync::mpsc::unbounded_channel();
                    let mut conn = crate::Conn {
                        attested: false,
                        settings_granted: false,
                        guest: None,
                        actor: Actor::user(),
                        peer: None,
                        peer_key: None,
                        events,
                        output: None,
                    };
                    daemon.events_subscribe(&mut conn, None).await.unwrap();
                    received.push(frames);
                }
                daemon.bus.emit(Actor::user(), EventData::RailChanged);
                for frames in &mut received {
                    frames.recv().await.unwrap();
                }
            });
            let measured = allocation_counter::measure(|| {
                runtime.block_on(async {
                    daemon.bus.emit(Actor::user(), EventData::RailChanged);
                    for frames in &mut received {
                        let frame = frames.recv().await.unwrap();
                        std::hint::black_box(&frame);
                        drop(frame);
                    }
                });
            });
            let mut texts = Vec::new();
            runtime.block_on(async {
                daemon.bus.emit(Actor::user(), EventData::RailChanged);
                for frames in &mut received {
                    let crate::connection::Frame::Shared(line) = frames.recv().await.unwrap()
                    else {
                        panic!("a subscriber frame shares the encoded line")
                    };
                    texts.push(String::from_utf8(line.to_vec()).unwrap());
                }
            });
            (measured.count_total as usize, texts)
        }

        let (one, _) = frames_for(1);
        let (ten, texts) = frames_for(10);
        assert_eq!(one, ten, "allocations per event at 1 and 10 subscribers");
        assert!(texts.windows(2).all(|pair| pair[0] == pair[1]));
    }
}
