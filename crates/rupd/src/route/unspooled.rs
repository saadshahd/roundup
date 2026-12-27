use std::collections::{HashMap, VecDeque};
use std::time::Duration;

use backon::{ConstantBuilder, Retryable};

use super::*;

const RETRY: Duration = Duration::from_secs(2);

struct Signal {
    after: u64,
    actor: Actor,
    params: Value,
}

#[derive(Default)]
pub(crate) struct Unspooled(parking_lot::Mutex<HashMap<String, VecDeque<Signal>>>);

impl Daemon {
    pub(super) fn keep_unspooled(&self, agent: &str, after: u64, actor: Actor, params: Value) {
        let signal = Signal {
            after,
            actor,
            params,
        };
        let mut waiting = self.unspooled.0.lock();
        if let Some(signals) = waiting.get_mut(agent) {
            signals.push_back(signal);
            return;
        }
        waiting.insert(agent.to_owned(), VecDeque::from([signal]));
        drop(waiting);
        let (Some(me), agent) = (self.me.get().cloned(), agent.to_owned()) else {
            return;
        };
        tokio::spawn(async move {
            let settle = || async {
                let Some(daemon) = me.upgrade() else {
                    return Ok(());
                };
                let applied = daemon.retry_unspooled(&agent).await;
                if daemon.none_unspooled(&agent) {
                    return Ok(());
                }
                Err(applied.map_or_else(|err| err.to_string(), |()| "its report is awaited".into()))
            };
            let retry = ConstantBuilder::default()
                .with_delay(RETRY)
                .without_max_times();
            let _ = settle
                .retry(retry)
                .notify(|why: &String, _| {
                    log::warn!("an unspooled Signal of Agent {agent} is not applied yet: {why}");
                })
                .await;
        });
    }

    async fn retry_unspooled(&self, agent: &str) -> Result<(), RpcError> {
        let live = self.reports.of(agent);
        let mut mark = live.lock().await;
        let applied = self.last_applied(&mut mark, agent).await?;
        self.apply_unspooled(agent, applied + 1).await
    }

    fn none_unspooled(&self, agent: &str) -> bool {
        let mut waiting = self.unspooled.0.lock();
        let none = waiting.get(agent).is_none_or(VecDeque::is_empty);
        if none {
            waiting.remove(agent);
        }
        none
    }

    pub(super) async fn apply_unspooled(&self, agent: &str, next: u64) -> Result<(), RpcError> {
        loop {
            let first = self.unspooled.0.lock().get(agent).and_then(|signals| {
                let first = signals.front().filter(|signal| signal.after < next)?;
                Some((first.actor.clone(), first.params.clone()))
            });
            let Some((actor, params)) = first else {
                return Ok(());
            };
            let mut conn = Conn {
                attested: false,
                settings_granted: false,
                guest: None,
                actor,
                peer: None,
                peer_key: None,
                events: mpsc::unbounded_channel().0,
                output: None,
            };
            match self.route(&mut conn, "agent.signal", params).await {
                Err(err) if matches!(err.code, code::NOT_FOUND | code::INVALID_PARAMS) => {
                    log::warn!("an unspooled Signal of Agent {agent} was refused: {err}");
                }
                applied => drop(applied?),
            }
            if let Some(signals) = self.unspooled.0.lock().get_mut(agent) {
                signals.pop_front();
            }
            self.rail_told.recheck.notify_one();
        }
    }

    pub(super) async fn last_applied(
        &self,
        mark: &mut marks::LiveMark,
        agent: &str,
    ) -> Result<u64, RpcError> {
        if let Some(seq) = mark.seq {
            return Ok(seq);
        }
        let who = agent.to_owned();
        let read = mark
            .with_db(self.data_dir.join("project.db"), move |db| {
                crate::data::read_mark(db, &who)
            })
            .await
            .map_err(RpcError::internal)?;
        mark.seq = Some(read);
        Ok(read)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tests::{daemon_with_agent, mark, report_of};
    use contracts::Kind;
    use serde_json::json;

    fn labels(events: &mut rpc::Live) -> Vec<Kind> {
        std::iter::from_fn(|| events.try_recv().ok())
            .filter_map(|event| match event.data {
                contracts::EventData::AgentStatus(told) => Some(told.status.kind),
                _ => None,
            })
            .collect()
    }

    #[tokio::test]
    async fn a8473p_an_unspooled_signal_is_applied_between_the_reports_around_it() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = daemon_with_agent(dir.path());
        let ask = json!({"hook_event_name":"UserPromptSubmit","prompt":"go"});
        let stop = json!({"hook_event_name":"Stop"});
        let mut events = daemon.bus.subscribe();

        assert_eq!(
            report_of(&daemon, stop, "1:1+").await["result"],
            json!({"ack": "1:1+"})
        );
        report_of(&daemon, ask.clone(), "1:1").await;
        assert_eq!(
            labels(&mut events),
            [Kind::Working],
            "the Stop waits its turn"
        );
        report_of(&daemon, ask, "1:3").await;
        assert_eq!(labels(&mut events), [Kind::Idle, Kind::Working]);
        assert_eq!(mark(&daemon, "1"), 3);
    }

    #[tokio::test]
    async fn a8473p_an_unspooled_signal_is_applied_without_a_later_report() {
        let dir = tempfile::tempdir().unwrap();
        let daemon = Arc::new(daemon_with_agent(dir.path()));
        daemon.me.get_or_init(|| Arc::downgrade(&daemon));
        let ask = json!({"hook_event_name":"UserPromptSubmit","prompt":"go"});
        report_of(&daemon, json!({"hook_event_name":"Stop"}), "1:1+").await;
        let mut events = daemon.bus.subscribe();
        report_of(&daemon, ask, "1:1").await;
        tokio::time::timeout(std::time::Duration::from_secs(30), async {
            while !matches!(
                events.recv().await.unwrap().data,
                contracts::EventData::AgentStatus(told) if told.status.kind == Kind::Idle
            ) {}
        })
        .await
        .expect("the unspooled Stop is applied");
    }
}
