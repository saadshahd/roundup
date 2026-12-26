use contracts::Actor;
use std::sync::Weak;

use contracts::extension::{
    AgentEvent, AgentResult, Capability, StallCause, ToExtension, TodoEvent,
};
use contracts::{EventData, Kind};
use serde_json::json;
use todos::Notice;
use tokio::sync::broadcast::error::RecvError;

use super::Host;
use super::child::Child;
use super::manifest::Manifest;
use super::node::node_id;
use crate::Daemon;

impl Host {
    pub(super) async fn tell(&self, daemon: &Daemon, notice: Notice) {
        let Notice {
            holder,
            todo,
            hold,
            event,
            answer,
            ready,
        } = notice;
        if self.may_own_todos(&holder.id) {
            let frame = ToExtension::Todo {
                id: todo,
                hold,
                event,
                answer,
                ready,
            };
            let child = self.state.lock().loaded.iter().find_map(|(dir, loaded)| {
                (node_id(dir) == holder.id)
                    .then(|| loaded.live.clone())
                    .flatten()
            });
            match child {
                Some(child) if child.send(&frame).await.is_ok() => {}
                _ => self.unheard.lock().push((holder.id.clone(), frame)),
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
        let missed: Vec<ToExtension> = {
            let mut unheard = self.unheard.lock();
            let (mine, rest) = unheard.drain(..).partition(|(id, _)| *id == actor);
            *unheard = rest;
            mine.into_iter().map(|(_, frame)| frame).collect()
        };
        for frame in missed {
            let _ = child.send(&frame).await;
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
                    if status.status.kind == Kind::Idle {
                        host.tell_idle(&status.id).await;
                        continue;
                    }
                    host.idled.lock().remove(&status.id);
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
                daemon.extensions.idled.lock().remove(&status.id);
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
        }
    }

    async fn tell_ended(&self, agent: &str, result: AgentResult) {
        self.stalled.lock().remove(agent);
        let Some(dir) = self.heard_agents.lock().remove(agent) else {
            return;
        };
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
            waiting_on: Vec::new(),
        };
        self.send_agent_frame(&dir, agent, frame).await;
    }

    async fn tell_idle(&self, agent: &str) {
        let Some(dir) = self.heard_agents.lock().get(agent).cloned() else {
            return;
        };
        {
            let mut stalled = self.stalled.lock();
            match stalled.get(agent) {
                Some(StallCause::NeverStarted | StallCause::AskingAtStartup) => return,
                Some(_) => {
                    stalled.remove(agent);
                }
                None => {}
            }
        }
        if !self.idled.lock().insert(agent.to_owned()) {
            return;
        }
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
