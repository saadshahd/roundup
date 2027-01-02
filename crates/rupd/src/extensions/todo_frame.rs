use contracts::Actor;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::sync::{Arc, Weak, atomic::Ordering};

use contracts::agent::RailNode;
use contracts::extension::{
    AgentEvent, AgentResult, Capability, PrStanding, StallCause, ToExtension, TodoEvent,
};
use contracts::{EventData, Kind};
use serde_json::json;
use todos::Notice;
use tokio::sync::broadcast::error::RecvError;

use super::Host;
use super::child::Child;
use super::idle_gate::{SETTLE, open_work};
use super::manifest::Manifest;
use super::node::node_id;
use crate::Daemon;

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Heard {
    pub agents: HashMap<String, String>,
    pub todos: Vec<(u32, String, String)>,
    pub idled: HashSet<String>,
    #[serde(default)]
    pub ends: Vec<(String, ToExtension)>,
}

fn is_end(frame: &ToExtension) -> bool {
    matches!(
        frame,
        ToExtension::Todo { pr: Some(pr), .. }
            if matches!(pr.state, PrStanding::Merged | PrStanding::Closed)
    )
}

impl Host {
    pub(super) fn keep_heard(&self) {
        let Some(path) = &self.heard_file else {
            return;
        };
        let now = Heard {
            agents: self.heard_agents.lock().clone(),
            todos: self.todo_agents.lock().clone(),
            idled: self.idled.lock().clone(),
            ends: self
                .unheard
                .lock()
                .iter()
                .filter(|(_, frame)| is_end(frame))
                .cloned()
                .collect(),
        };
        let _ = super::record::update(path, |kept: &mut Heard| {
            *kept = now;
            true
        });
    }

    pub(super) async fn hear_again(&self, daemon: &Arc<Daemon>) {
        let heard: Vec<String> = self.heard_agents.lock().keys().cloned().collect();
        let Ok(nodes) = daemon.rail.tree() else {
            return;
        };
        for agent in heard {
            let node = nodes.iter().find(|node| node.id == agent);
            let kind = node
                .and_then(|node| node.status())
                .map(|status| status.kind);
            let running = node.is_some_and(|node| !messages::ended(node));
            match kind {
                Some(Kind::Error) if running => self.tell_idle(daemon, &agent).await,
                None | Some(Kind::Done | Kind::Error) => {
                    let result = if kind == Some(Kind::Error) {
                        AgentResult::Error
                    } else {
                        AgentResult::Done
                    };
                    self.forget_idle(&agent);
                    self.tell_ended(&agent, result).await;
                }
                Some(Kind::Idle) => self.tell_idle(daemon, &agent).await,
                Some(_) => {}
            }
        }
    }

    pub(super) async fn tell(&self, daemon: &Daemon, notice: Notice) {
        let Notice {
            holder,
            todo,
            hold,
            event,
            answer,
            ready,
            pr,
        } = notice;
        if self.may_own_todos(&holder.id) {
            let frame = ToExtension::Todo {
                id: todo,
                hold,
                event,
                answer,
                ready,
                pr,
            };
            let child = self.state.lock().loaded.iter().find_map(|(dir, loaded)| {
                (node_id(dir) == holder.id)
                    .then(|| loaded.live.clone())
                    .flatten()
            });
            match child {
                Some(child) if child.send(&frame).await.is_ok() => {}
                _ => {
                    let end = is_end(&frame);
                    self.unheard.lock().push((holder.id.clone(), frame));
                    if end {
                        self.keep_heard();
                    }
                }
            }
        }
        if event == TodoEvent::Taken {
            self.stop_ci_of_hold(daemon, hold).await;
        }
        if matches!(event, TodoEvent::Taken | TodoEvent::Lapsed) {
            self.stop_agents_for(daemon, &holder, todo).await;
        }
    }

    pub(super) async fn tell_unheard(&self, dir: &str, child: &Child) {
        let actor = node_id(dir);
        let owns_todos = self
            .state
            .lock()
            .loaded
            .get(dir)
            .is_some_and(|loaded| loaded.granted.contains(&Capability::TodosOwn));
        let missed: Vec<ToExtension> = {
            let mut unheard = self.unheard.lock();
            let (mine, rest) = unheard.drain(..).partition(|(id, _)| *id == actor);
            *unheard = rest;
            mine.into_iter().map(|(_, frame)| frame).collect()
        };
        let ended = missed.iter().any(is_end);
        for frame in missed {
            if !owns_todos && matches!(frame, ToExtension::Agent { .. }) {
                continue;
            }
            let _ = child.send(&frame).await;
        }
        if ended {
            self.keep_heard();
        }
    }

    async fn stop_agents_for(&self, daemon: &Daemon, holder: &Actor, todo: u32) {
        let agents: Vec<String> = {
            let mut runs = self.todo_agents.lock();
            let (gone, kept) = runs
                .drain(..)
                .partition(|(t, dir, _)| *t == todo && node_id(dir) == holder.id);
            *runs = kept;
            gone.into_iter().map(|(_, _, agent)| agent).collect()
        };
        self.keep_heard();
        let Some(agent) = daemon.modules.get("agent") else {
            return;
        };
        let ctx = daemon.ctx(Actor::daemon());
        for id in agents {
            if let Err(err) = agent.call(&ctx, "agent.stop", json!({ "id": id })).await {
                log::warn!("extension agent {id} not stopped: {err}");
            }
        }
    }
}

pub(super) async fn hear_agents_end(mut events: rpc::Live, daemon: Weak<Daemon>) {
    loop {
        match events.recv().await {
            Ok(event) => {
                let EventData::AgentStatus(status) = event.data else {
                    continue;
                };
                let Some(daemon) = daemon.upgrade() else {
                    return;
                };
                if !status.ended {
                    let host = &daemon.extensions;
                    if host.heard_agents.lock().contains_key(&status.id) {
                        host.note_open_work(&daemon, &status.id, status.status.kind);
                    }
                    host.recheck_waited(&daemon, &status.id).await;
                    if matches!(status.status.kind, Kind::Idle | Kind::Error) {
                        host.tell_idle(&daemon, &status.id).await;
                        continue;
                    }
                    if host.idled.lock().remove(&status.id) {
                        host.keep_heard();
                    }
                    if status.status.kind != Kind::Working {
                        continue;
                    }
                    if status.status.label == agents::STALLED {
                        host.tell_stalled(&status.id, StallCause::Quiet).await;
                    } else {
                        host.stalled.lock().remove(&status.id);
                    }
                    continue;
                }
                daemon.extensions.forget_idle(&status.id);
                daemon.extensions.stalled.lock().remove(&status.id);
                let result = if status.status.kind == Kind::Error {
                    AgentResult::Error
                } else {
                    AgentResult::Done
                };
                daemon.extensions.tell_ended(&status.id, result).await;
            }
            Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

impl Host {
    pub(super) fn hear_end_of(&self, agent: &str, manifest: &Manifest) {
        if manifest.granted.contains(&Capability::TodosOwn) {
            self.heard_agents
                .lock()
                .insert(agent.to_owned(), manifest.dir.clone());
            self.keep_heard();
        }
    }

    async fn tell_ended(&self, agent: &str, result: AgentResult) {
        self.stalled.lock().remove(agent);
        let Some(dir) = self.heard_agents.lock().remove(agent) else {
            return;
        };
        self.keep_heard();
        let frame = ToExtension::Agent {
            event: AgentEvent::Ended,
            agent: agent.to_owned(),
            result,
            cause: None,
            waiting_on: Vec::new(),
        };
        self.send_agent_frame(&dir, agent, frame).await;
    }

    pub(super) async fn tell_stalled(&self, agent: &str, cause: StallCause) {
        self.tell_stalled_on(agent, cause, Vec::new()).await;
    }

    async fn tell_stalled_on(&self, agent: &str, cause: StallCause, waiting_on: Vec<String>) {
        let Some(dir) = self.heard_agents.lock().get(agent).cloned() else {
            return;
        };
        if self
            .stalled
            .lock()
            .insert(agent.to_owned(), cause)
            .is_some()
        {
            return;
        }
        let frame = ToExtension::Agent {
            event: AgentEvent::Stalled,
            agent: agent.to_owned(),
            result: AgentResult::Done,
            cause: Some(cause),
            waiting_on,
        };
        self.send_agent_frame(&dir, agent, frame).await;
    }

    fn open_work_of(&self, daemon: &Daemon, agent: &str) -> bool {
        let Ok(nodes) = daemon.rail.tree() else {
            return false;
        };
        let waits = daemon
            .sender
            .get()
            .and_then(|messages| messages.open_waits().ok())
            .unwrap_or_default();
        open_work(agent, &nodes, &waits)
    }

    fn forget_idle(&self, agent: &str) {
        self.idled.lock().remove(agent);
        self.waited.lock().remove(agent);
        self.settling.lock().remove(agent);
        self.keep_heard();
    }

    fn note_open_work(&self, daemon: &Arc<Daemon>, agent: &str, kind: Kind) {
        let stalled = self.stalled.lock().get(agent) == Some(&StallCause::Waiting);
        if stalled
            && self
                .waiting_gap(daemon, agent)
                .is_some_and(|gap| gap < agents::STALL_MS)
        {
            self.stalled.lock().remove(agent);
        }
        if self.open_work_of(daemon, agent) {
            self.waited.lock().insert(agent.to_owned());
            self.settling.lock().remove(agent);
            self.arm_waiting(daemon, agent);
        } else if kind == Kind::Working {
            self.waited.lock().remove(agent);
            self.settling.lock().remove(agent);
        }
    }

    async fn recheck_waited(&self, daemon: &Arc<Daemon>, event_of: &str) {
        let waited: Vec<String> = self
            .waited
            .lock()
            .iter()
            .filter(|id| id.as_str() != event_of)
            .cloned()
            .collect();
        if waited.is_empty() {
            return;
        }
        let Ok(nodes) = daemon.rail.tree() else {
            return;
        };
        for id in waited {
            let idle = nodes
                .iter()
                .find(|node| node.id == id)
                .and_then(RailNode::status)
                .is_some_and(|status| status.kind == Kind::Idle);
            if idle {
                self.tell_idle(daemon, &id).await;
            }
        }
    }

    fn waits_on_ids(&self, daemon: &Daemon, agent: &str) -> Vec<String> {
        let mut ids: Vec<String> = Vec::new();
        if let Some(messages) = daemon.sender.get() {
            for wake in messages.wakes().unwrap_or_default() {
                if wake.waiter == agent {
                    ids.extend(wake.ids);
                }
            }
            for (waiter, asked) in messages.open_waits().unwrap_or_default() {
                if waiter == agent {
                    ids.extend(asked);
                }
            }
        }
        if let Ok(nodes) = daemon.rail.tree() {
            ids.extend(
                nodes
                    .iter()
                    .filter(|node| node.parent.as_deref() == Some(agent) && node.is_agent())
                    .map(|node| node.id.clone()),
            );
        }
        ids.sort();
        ids.dedup();
        ids
    }

    fn waiting_names(&self, daemon: &Daemon, agent: &str) -> Vec<String> {
        let mut names: Vec<String> = daemon
            .rail
            .tree()
            .ok()
            .and_then(|nodes| {
                nodes
                    .iter()
                    .find(|node| node.id == agent)
                    .and_then(RailNode::door)
                    .map(|door| door.waits.iter().map(|wait| wait.name.clone()).collect())
            })
            .unwrap_or_default();
        for id in self.waits_on_ids(daemon, agent) {
            let name = daemon
                .rail
                .tree()
                .ok()
                .and_then(|nodes| nodes.into_iter().find(|node| node.id == id))
                .map_or(id, |node| node.name.clone());
            if !names.contains(&name) {
                names.push(name);
            }
        }
        names
    }

    fn waiting_gap(&self, daemon: &Daemon, agent: &str) -> Option<i64> {
        daemon.agents.silent_ms(agent)?;
        let mut ids = self.waits_on_ids(daemon, agent);
        ids.push(agent.to_owned());
        ids.iter()
            .filter_map(|id| daemon.agents.silent_ms(id))
            .min()
    }

    fn arm_waiting(&self, daemon: &Arc<Daemon>, agent: &str) {
        if !self.waiting.lock().insert(agent.to_owned()) {
            return;
        }
        let (daemon, agent) = (Arc::downgrade(daemon), agent.to_owned());
        tokio::spawn(async move {
            loop {
                let Some(daemon) = daemon.upgrade() else {
                    return;
                };
                let host = &daemon.extensions;
                let Some(gap) = host.waiting_gap(&daemon, &agent) else {
                    break;
                };
                if !host.open_work_of(&daemon, &agent) {
                    break;
                }
                if gap >= agents::STALL_MS {
                    let names = host.waiting_names(&daemon, &agent);
                    host.tell_stalled_on(&agent, StallCause::Waiting, names)
                        .await;
                    break;
                }
                let rest = u64::try_from(agents::STALL_MS - gap).unwrap_or(1).max(1);
                rest_for(rest).await;
            }
            if let Some(daemon) = daemon.upgrade() {
                daemon.extensions.waiting.lock().remove(&agent);
            }
        });
    }

    async fn tell_idle(&self, daemon: &Arc<Daemon>, agent: &str) {
        if !self.heard_agents.lock().contains_key(agent) {
            return;
        }
        if matches!(
            self.stalled.lock().get(agent),
            Some(StallCause::NeverStarted | StallCause::AskingAtStartup)
        ) {
            return;
        }
        if self.open_work_of(daemon, agent) {
            self.waited.lock().insert(agent.to_owned());
            self.settling.lock().remove(agent);
            return;
        }
        if !self.waited.lock().contains(agent) {
            self.send_idle(agent).await;
            return;
        }
        if self.settling.lock().contains_key(agent) {
            return;
        }
        let number = self.settles.fetch_add(1, Ordering::SeqCst);
        self.settling.lock().insert(agent.to_owned(), number);
        let (daemon, agent) = (Arc::downgrade(daemon), agent.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(SETTLE).await;
            let Some(daemon) = daemon.upgrade() else {
                return;
            };
            let host = &daemon.extensions;
            {
                let mut settling = host.settling.lock();
                if settling.remove(&agent) != Some(number) {
                    return;
                }
            }
            if host.open_work_of(&daemon, &agent) {
                return;
            }
            host.waited.lock().remove(&agent);
            host.send_idle(&agent).await;
        });
    }

    async fn send_idle(&self, agent: &str) {
        let Some(dir) = self.heard_agents.lock().get(agent).cloned() else {
            return;
        };
        self.stalled.lock().remove(agent);
        if !self.idled.lock().insert(agent.to_owned()) {
            return;
        }
        self.keep_heard();
        let frame = ToExtension::Agent {
            event: AgentEvent::Idle,
            agent: agent.to_owned(),
            result: AgentResult::Done,
            cause: None,
            waiting_on: Vec::new(),
        };
        self.send_agent_frame(&dir, agent, frame).await;
    }

    async fn send_agent_frame(&self, dir: &str, agent: &str, frame: ToExtension) {
        let child = {
            let state = self.state.lock();
            match state.loaded.get(dir) {
                None => Some(None),
                Some(loaded) => loaded
                    .granted
                    .contains(&Capability::TodosOwn)
                    .then(|| loaded.live.clone()),
            }
        };
        match child {
            Some(Some(child)) => {
                if let Err(err) = child.send(&frame).await {
                    log::warn!("an extension did not hear {agent}: {err}");
                    self.unheard.lock().push((node_id(dir), frame));
                }
            }
            Some(None) => self.unheard.lock().push((node_id(dir), frame)),
            None => {}
        }
    }
}

async fn rest_for(ms: u64) {
    tokio::time::sleep(std::time::Duration::from_millis(ms)).await;
}
