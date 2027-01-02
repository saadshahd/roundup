use crate::*;
use contracts::EventData;
use contracts::agent::{DayKept, NodeKind, RailNode, Role};
use std::collections::{HashMap, HashSet};
use std::time::Duration;
use tokio::sync::broadcast::error::RecvError;

pub(crate) struct Acts {
    agents: Arc<agents::Agents>,
    sender: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    reader: digest::Reader,
    jobs: crate::jobs::Jobs,
    bus: rpc::Bus,
}

impl Acts {
    pub(crate) fn new(daemon: &Daemon) -> Self {
        Self {
            agents: Arc::clone(&daemon.agents),
            sender: Arc::clone(&daemon.sender),
            reader: daemon.reader(),
            jobs: crate::jobs::Jobs::new(daemon),
            bus: daemon.bus.clone(),
        }
    }

    pub(crate) fn asks(
        &self,
        rail: &[RailNode],
        scope: &str,
    ) -> Result<(Vec<String>, Vec<DayKept>), RpcError> {
        let index = crate::rail_index::RailIndex::new(rail);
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
        let live: Vec<&RailNode> = rail
            .iter()
            .filter(|n| {
                n.kind() == NodeKind::Agent
                    && index.is_under(n, scope)
                    && self.agents.live_agent(&n.id)
            })
            .collect();
        let kept = live
            .iter()
            .filter(|n| open_jobs.contains(&n.id))
            .map(|n| DayKept {
                id: n.id.clone(),
                reason: contracts::workstream::ClearRefusal::Unreported,
            })
            .collect();
        let asked = live
            .iter()
            .filter(|n| {
                !open_jobs.contains(&n.id)
                    && !self.jobs.waiting(&n.id)
                    && n.status().map(|s| s.kind) != Some(contracts::Kind::NeedsYou)
            })
            .map(|n| n.id.clone())
            .collect();
        Ok((asked, kept))
    }

    pub(crate) async fn starts(
        &self,
        actor: &Actor,
        rail: &[RailNode],
        scope: &str,
    ) -> Vec<String> {
        let index = crate::rail_index::RailIndex::new(rail);
        let mut ids = Vec::new();
        for node in rail
            .iter()
            .filter(|n| n.kind() == NodeKind::Agent && index.is_under(n, scope))
        {
            if self.agents.pickable(&node.id, false).await.is_err()
                || self.jobs.current_reported(&node.id)
            {
                continue;
            }
            let note = self
                .reader
                .call::<contracts::pad::Pad>(
                    "pad",
                    "pad.read",
                    json!({"name": format!("note-{}", node.id)}),
                    actor.clone(),
                )
                .await;
            if !note.is_err_and(|err| err.code == rpc::code::NOT_FOUND) {
                ids.push(node.id.clone());
            }
        }
        ids
    }

    pub(crate) async fn tell(&self) {
        let Ok(rail) = self.reader.rail().await else {
            return;
        };
        let asked: HashSet<String> = self
            .asks(&rail, "project")
            .map(|(asked, _)| asked.into_iter().collect())
            .unwrap_or_default();
        let started: HashSet<String> = self
            .starts(&Actor::daemon(), &rail, "project")
            .await
            .into_iter()
            .collect();
        let acts: HashMap<String, (bool, bool)> = rail
            .iter()
            .filter(|n| n.kind() == NodeKind::Agent)
            .map(|n| {
                (
                    n.id.clone(),
                    (asked.contains(&n.id), started.contains(&n.id)),
                )
            })
            .collect();
        let moved: HashSet<String> = self.agents.set_acts(acts.clone()).into_iter().collect();
        let changed: Vec<RailNode> = rail
            .into_iter()
            .filter(|n| moved.contains(&n.id))
            .map(|mut n| {
                let flags = acts.get(&n.id).copied();
                if let (Role::Agent(agent), Some((call, pick))) = (&mut n.role, flags) {
                    agent.can_call_it_a_day = call;
                    agent.can_pick_up = pick;
                }
                n
            })
            .collect();
        if !changed.is_empty() {
            self.bus
                .emit(Actor::daemon(), EventData::RailNodesChanged(changed));
        }
    }
}

fn moves(data: &EventData) -> bool {
    matches!(
        data,
        EventData::RailChanged
            | EventData::AgentStatus(_)
            | EventData::PadChanged(_)
            | EventData::MessageSent(_)
            | EventData::MessageDelivered(_)
            | EventData::MessageDropped(_)
    )
}

pub(crate) async fn keep(mut events: rpc::Live, acts: Acts) {
    acts.tell().await;
    loop {
        match events.recv().await {
            Ok(event) if !moves(&event.data) => continue,
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
        while let Ok(Ok(_)) = tokio::time::timeout(Duration::from_millis(30), events.recv()).await {
        }
        acts.tell().await;
    }
}
