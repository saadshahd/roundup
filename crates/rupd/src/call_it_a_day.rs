//! PU3: `agent.callItADay` asks every live Agent under a scope for its pickup note, then stops it.
use crate::*;
use contracts::EventData;
use contracts::agent::{CallItADayParams, CalledItADay, DayEnded, DayKept, NodeKind};
use std::collections::HashSet;
use std::time::Duration;

/// How long, on the injected clock, an Agent has to write its note after the ask.
pub(crate) const NOTE_WAIT_MS: i64 = 120_000;

impl Daemon {
    pub(crate) fn day(&self) -> Result<Day, RpcError> {
        Ok(Day {
            module: self
                .modules
                .get("agent")
                .cloned()
                .ok_or_else(|| RpcError::internal("agent module is not registered"))?,
            touches: Arc::clone(&self.touches),
            agents: Arc::clone(&self.agents),
            events: self.bus.subscribe(),
            bus: self.bus.clone(),
            reader: self.reader(),
            reports: crate::context_handoff::Reports::new(self),
        })
    }

    pub(crate) async fn call_it_a_day(
        &self,
        p: CallItADayParams,
    ) -> Result<CalledItADay, RpcError> {
        let rail = self.rail().await?;
        let scope = p.scope;
        if scope != "project" && !rail.iter().any(|n| n.id == scope) {
            return Err(RpcError::not_found(&scope));
        }
        let index = crate::rail_index::RailIndex::new(&rail);
        let reports = crate::context_handoff::Reports::new(self);
        let open_jobs: HashSet<String> = match self.sender.get() {
            Some(messages) => self
                .agents
                .open_jobs(|agent| {
                    Ok(messages
                        .result_reports(agent)?
                        .into_iter()
                        .map(|report| report.attempt)
                        .collect())
                })?
                .into_iter()
                .map(|job| job.id)
                .collect(),
            None => HashSet::new(),
        };
        let live: Vec<&contracts::agent::RailNode> = rail
            .iter()
            .filter(|n| {
                n.kind() == NodeKind::Agent
                    && index.is_under(n, &scope)
                    && self.agents.live_agent(&n.id)
            })
            .collect();
        let kept: Vec<DayKept> = live
            .iter()
            .filter(|n| open_jobs.contains(&n.id))
            .map(|n| DayKept {
                id: n.id.clone(),
                reason: contracts::workstream::ClearRefusal::Unreported,
            })
            .collect();
        let asked: Vec<String> = rail
            .iter()
            .filter(|n| {
                n.kind() == NodeKind::Agent
                    && index.is_under(n, &scope)
                    && self.agents.live_agent(&n.id)
                    && !open_jobs.contains(&n.id)
                    && !reports.waiting(&n.id)
                    && n.status().map(|s| s.kind) != Some(contracts::Kind::NeedsYou)
            })
            .map(|n| n.id.clone())
            .collect();
        let day = self.day()?;
        let waiting = asked.clone();
        let mut busy = HashSet::new();
        for id in &asked {
            if rail
                .iter()
                .find(|n| &n.id == id)
                .and_then(|n| n.status())
                .is_some_and(|s| s.kind == contracts::Kind::Working)
            {
                busy.insert(id.clone());
            }
        }
        if !asked.is_empty() {
            tokio::spawn(day.run(waiting, busy));
        }
        Ok(CalledItADay { asked, kept })
    }
}

pub(crate) struct Day {
    module: Arc<dyn Module>,
    touches: Arc<Touches>,
    pub(crate) agents: Arc<agents::Agents>,
    pub(crate) events: rpc::Live,
    pub(crate) bus: rpc::Bus,
    pub(crate) reader: digest::Reader,
    pub(crate) reports: crate::context_handoff::Reports,
}

impl Day {
    pub(crate) fn touches(&self) -> Arc<Touches> {
        Arc::clone(&self.touches)
    }

    pub(crate) async fn call(
        &self,
        method: &str,
        params: serde_json::Value,
    ) -> Result<(), RpcError> {
        let ctx = Ctx {
            actor: Actor::user(),
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        };
        self.module.call(&ctx, method, params).await.map(drop)
    }

    pub(crate) async fn ask(&self, id: &str) {
        let text = agents::note_ask(id);
        let sent = self
            .call("agent.prompt", json!({"id": id, "text": text}))
            .await;
        if let Err(err) = sent {
            log::warn!("rupd: call it a day: {id} not asked: {}", err.message)
        }
    }

    /// Asks each idle Agent now and each working one at its next Stop; stops an Agent once its
    /// note Pad changes after the ask; keeps one that writes none within `NOTE_WAIT_MS`.
    async fn run(mut self, ids: Vec<String>, mut busy: HashSet<String>) {
        let mut due: std::collections::HashMap<String, i64> = std::collections::HashMap::new();
        for id in &ids {
            if !busy.contains(id) {
                self.ask(id).await;
                due.insert(id.clone(), self.agents.now() + NOTE_WAIT_MS);
            }
        }
        let (mut stopped, mut kept) = (Vec::new(), Vec::new());
        while !due.is_empty() || !busy.is_empty() {
            match tokio::time::timeout(Duration::from_millis(25), self.events.recv()).await {
                Ok(Ok(event)) => match &event.data {
                    EventData::AgentStatus(s)
                        if busy.contains(&s.id) && s.status.kind == contracts::Kind::Idle =>
                    {
                        busy.remove(&s.id);
                        if self.reports.waiting(&s.id) {
                            continue;
                        }
                        self.ask(&s.id).await;
                        due.insert(s.id.clone(), self.agents.now() + NOTE_WAIT_MS);
                    }
                    EventData::AgentStatus(s) if s.ended && busy.remove(&s.id) => {
                        kept.push(s.id.clone());
                    }
                    EventData::PadChanged(pad) => {
                        let id = due
                            .keys()
                            .find(|id| pad.name == format!("note-{id}"))
                            .cloned();
                        if let Some(id) = id {
                            due.remove(&id);
                            if self.reports.waiting(&id) {
                                continue;
                            }
                            let ended = self.call("agent.stop", json!({"id": id})).await;
                            match ended {
                                Ok(()) => stopped.push(id),
                                Err(_) => kept.push(id),
                            }
                        }
                    }
                    _ => {}
                },
                Ok(Err(tokio::sync::broadcast::error::RecvError::Closed)) => return,
                _ => {}
            }
            let now = self.agents.now();
            let late: Vec<String> = due
                .iter()
                .filter(|(_, at)| **at <= now)
                .map(|(id, _)| id.clone())
                .collect();
            for id in late {
                due.remove(&id);
                kept.push(id);
            }
        }
        self.bus.emit(
            Actor::daemon(),
            EventData::AgentCallItADay(Box::new(DayEnded { stopped, kept })),
        );
    }
}
