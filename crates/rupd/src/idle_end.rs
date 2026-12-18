//! ISE8838a: the Daemon's clock for ending a reported idle Job's session.

use std::sync::Arc;
use std::time::Duration;

use agents::IdleWatch;

use crate::Daemon;

/// How often the Daemon looks for a Job whose ten idle minutes have passed.
const PASS_EVERY: Duration = Duration::from_secs(15);

const RESOURCES_EVERY: Duration = Duration::from_secs(5);

impl Daemon {
    /// One pass at the tokio clock's `now`; answers the Jobs it ended.
    pub async fn end_idle_jobs(&self, watch: &mut IdleWatch) -> Vec<String> {
        let Some(messages) = self.sender.get() else {
            return Vec::new();
        };
        let reported = |id: &str| {
            Ok(messages
                .result_reports(id)?
                .into_iter()
                .map(|report| report.attempt)
                .collect())
        };
        match self
            .agents
            .end_idle_jobs(watch, tokio::time::Instant::now(), reported)
            .await
        {
            Ok(ended) => ended,
            Err(err) => {
                log::warn!("idle end pass failed: {err}");
                Vec::new()
            }
        }
    }

    /// RE9023, RE9260: look for moved Resource numbers every `RESOURCES_EVERY` while an Agent
    /// works; while every Agent is idle, park on the event bus with no running timer.
    pub fn start_resource_pushes(self: &Arc<Self>) {
        let events = self.bus.subscribe();
        let check = Arc::downgrade(self);
        let push = Arc::downgrade(self);
        tokio::spawn(drive_resource_pushes(
            events,
            move || check.upgrade().map(|daemon| daemon.has_working_agent()),
            move || {
                let daemon = push.upgrade();
                async move {
                    if let Some(daemon) = daemon {
                        daemon.push_resource_changes().await;
                    }
                }
            },
        ));
    }

    pub fn start_pad_expiry(self: &Arc<Self>) {
        self.pads.start_expiry(
            self.ctx(contracts::Actor::user()),
            Duration::from_secs(3600),
        );
    }

    pub fn start_pad_answer_clear(self: &Arc<Self>) {
        let sender = Arc::clone(&self.sender);
        self.pads
            .start_answer_clear(self.ctx(contracts::Actor::daemon()), move || {
                match sender.get() {
                    Some(messages) => messages.history().map_err(|err| err.to_string()),
                    None => Ok(Vec::new()),
                }
            });
    }

    /// Run a pass every `PASS_EVERY` until the Daemon ends.
    pub fn start_idle_end(self: &Arc<Self>) {
        let daemon = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut watch = IdleWatch::default();
            let mut every = tokio::time::interval(PASS_EVERY);
            every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                every.tick().await;
                let Some(daemon) = daemon.upgrade() else {
                    break;
                };
                daemon.end_idle_jobs(&mut watch).await;
            }
        });
    }
}

fn may_change_working(data: &contracts::EventData) -> bool {
    matches!(
        data,
        contracts::EventData::AgentStatus(_) | contracts::EventData::TerminalChanged
    )
}

/// RE9260: push Resource changes every `RESOURCES_EVERY` while any Agent works; while every Agent
/// is idle, park on `events` with no running timer and read no process. `has_working` returns
/// `None` once the Daemon is gone.
async fn drive_resource_pushes<F, Fut>(
    mut events: rpc::Live,
    mut has_working: impl FnMut() -> Option<bool>,
    mut push: F,
) where
    F: FnMut() -> Fut,
    Fut: std::future::Future<Output = ()>,
{
    loop {
        loop {
            match has_working() {
                Some(true) => break,
                Some(false) => {}
                None => return,
            }
            loop {
                match events.recv().await {
                    Ok(event) if may_change_working(&event.data) => break,
                    Ok(_) => continue,
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => break,
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        }
        let mut every = tokio::time::interval_at(
            tokio::time::Instant::now() + RESOURCES_EVERY,
            RESOURCES_EVERY,
        );
        every.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        loop {
            tokio::select! {
                _ = every.tick() => {
                    match has_working() {
                        Some(true) => {}
                        Some(false) => break,
                        None => return,
                    }
                    push().await;
                }
                got = events.recv() => match got {
                    Ok(event) if may_change_working(&event.data) => match has_working() {
                        Some(true) => {}
                        Some(false) => break,
                        None => return,
                    },
                    Ok(_) => {}
                    Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => match has_working() {
                        Some(true) => {}
                        Some(false) => break,
                        None => return,
                    },
                    Err(tokio::sync::broadcast::error::RecvError::Closed) => return,
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::resources::{DiskRead, FakeTable, ProcTable, Sampler};
    use contracts::agent::{Ordinal, StatusEvent};
    use contracts::{Actor, EventData, Kind, Status};
    use parking_lot::Mutex;
    use std::collections::{HashMap, HashSet};

    fn status_data(id: &str, kind: Kind) -> EventData {
        EventData::AgentStatus(Box::new(StatusEvent {
            id: id.to_owned(),
            attempt: Ordinal::new(1).unwrap(),
            status_revision: Ordinal::new(1).unwrap(),
            status: Status {
                kind,
                label: String::new(),
                since: 0,
                finished: "0".to_owned(),
                waiting: None,
            },
            ended: false,
            end: None,
        }))
    }

    async fn settle() {
        for _ in 0..8 {
            tokio::task::yield_now().await;
        }
    }

    #[tokio::test(start_paused = true)]
    async fn re9260_idle_agents_cause_no_process_read_in_60_s() {
        let table = Arc::new(FakeTable::new(&[
            (10, 1, 100, 1.0),
            (11, 10, 50, 2.0),
            (20, 1, 200, 3.0),
            (21, 20, 75, 4.0),
            (99, 1, 500, 5.0),
        ]));
        let sampler = Arc::new(Sampler::with_procs(Arc::clone(&table) as Arc<dyn ProcTable>));
        let working = Arc::new(Mutex::new(Vec::<(String, u32)>::new()));
        let pushed = Arc::new(Mutex::new(Vec::<String>::new()));
        let bus = rpc::Bus::new();

        let check = Arc::clone(&working);
        let sample_working = Arc::clone(&working);
        let sample_with = Arc::clone(&sampler);
        let out = Arc::clone(&pushed);
        let task = tokio::spawn(drive_resource_pushes(
            bus.subscribe(),
            move || Some(!check.lock().is_empty()),
            move || {
                let running = sample_working.lock().clone();
                let sampler = Arc::clone(&sample_with);
                let out = Arc::clone(&out);
                async move {
                    if running.is_empty() {
                        return;
                    }
                    let now = sampler
                        .sample(&running, &HashMap::new(), DiskRead::AsWalked)
                        .await;
                    out.lock().extend(sampler.changed(&now));
                }
            },
        ));
        settle().await;

        // Every Agent is idle: 60 s pass with 0 process reads and 0 pushes.
        for _ in 0..12 {
            tokio::time::advance(RESOURCES_EVERY).await;
            settle().await;
        }
        assert!(table.asked().is_empty());
        assert!(pushed.lock().is_empty());

        // Agent `a` starts working while `b` stays idle and pid 99 runs elsewhere.
        working.lock().push(("a".to_owned(), 10));
        bus.emit(Actor::daemon(), status_data("a", Kind::Working));
        settle().await;
        tokio::time::advance(RESOURCES_EVERY).await;
        settle().await;
        assert_eq!(*pushed.lock(), ["a"]);
        assert_eq!(table.asked(), HashSet::from([10, 11]));

        // While `a` keeps working and its child grows, only `a`'s tree is read again.
        table.clear_asked();
        table.set(11, 10, 120, 4.0);
        tokio::time::advance(RESOURCES_EVERY).await;
        settle().await;
        assert_eq!(*pushed.lock(), ["a", "a"]);
        assert_eq!(table.asked(), HashSet::from([10, 11]));

        // Agent `a` returns to idle: reads stop and stay at 0 across the next 60 s.
        working.lock().clear();
        table.clear_asked();
        pushed.lock().clear();
        bus.emit(Actor::daemon(), status_data("a", Kind::Idle));
        settle().await;
        for _ in 0..12 {
            tokio::time::advance(RESOURCES_EVERY).await;
            settle().await;
        }
        assert!(table.asked().is_empty());
        assert!(pushed.lock().is_empty());

        drop(bus);
        task.await.unwrap();
    }
}
