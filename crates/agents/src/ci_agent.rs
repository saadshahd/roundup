use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use contracts::agent::{Ordinal, Place, RailNode, StatusEvent};
use contracts::{Actor, EventData, Kind, Status};
use rpc::{Ctx, RpcError};

use crate::Agents;
use crate::Shared;
use crate::rail::CiLink;

#[async_trait]
pub trait CiStops: Send + Sync {
    async fn stop(&self, ctx: &Ctx, link: &CiLink) -> Result<(), RpcError>;
}

#[derive(Clone, Default)]
pub struct CiStopSlot(Arc<OnceLock<Arc<dyn CiStops>>>);

impl CiStopSlot {
    pub fn bind(&self, stops: Arc<dyn CiStops>) {
        let _ = self.0.set(stops);
    }
}

pub struct CiAgent<'a> {
    pub agent: &'a str,
    pub hold: &'a str,
    pub todo: u32,
    pub dir: &'a str,
    pub place: Place,
}

impl Agents {
    pub fn ci_agent(
        &self,
        ctx: &Ctx,
        ci: &CiAgent<'_>,
        status: Option<(Kind, &str)>,
    ) -> Result<(RailNode, bool), RpcError> {
        let link = CiLink {
            agent: ci.agent.to_owned(),
            hold: ci.hold.to_owned(),
            todo: ci.todo,
            place: ci.place.clone(),
            dir: Some(ci.dir.to_owned()),
            status: None,
        };
        let name = ci.agent.rsplit('/').next().unwrap_or(ci.agent);
        let (node, made) = self.shared.rail().ensure_ci_agent(name, &link)?;
        if let Some((kind, label)) = status.or_else(|| made.then_some((Kind::Working, "starting")))
        {
            self.shared.show_ci_status(&node.id, kind, label);
        }
        if made {
            ctx.touch(contracts::Verb::Wrote, &format!("rail:{}", node.id))?;
            ctx.emit(EventData::RailChanged);
        }
        Ok((self.shared.node(&node.id)?, made))
    }
}

impl Agents {
    pub fn set_ci_commands(&self, id: &str, list: Vec<contracts::agent::SessionCommand>) {
        self.shared
            .ci_commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_owned(), list);
    }

    pub fn attach_ci_terminal(
        &self,
        ctx: &Ctx,
        id: &str,
        terminal_id: &str,
    ) -> Result<(), RpcError> {
        self.shared
            .rail()
            .attach_terminal(crate::rail::agent_id(id)?, terminal_id)?;
        Self::touch_rail(ctx, id)?;
        ctx.emit(EventData::RailChanged);
        Ok(())
    }
}

impl Shared {
    pub(crate) fn show_ci_status(&self, id: &str, kind: Kind, label: &str) {
        let status = Status {
            kind,
            label: label.to_owned(),
            since: (self.clock)(),
            finished: "0".into(),
            waiting: None,
        };
        self.rail_view
            .moved
            .fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        self.rail_view
            .statuses
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_owned(), status.clone());
        if let Ok(node) = crate::rail::agent_id(id) {
            let _ = self
                .rail()
                .update_ci_link(node, |link| link.status = Some(status.clone()));
        }
        self.bus.emit(
            Actor::daemon(),
            EventData::AgentStatus(Box::new(StatusEvent {
                end: None,
                ended: false,
                id: id.to_owned(),
                attempt: Ordinal::first(),
                status_revision: Ordinal::first(),
                status,
            })),
        );
    }
}

impl Agents {
    pub fn set_ci_dir(&self, id: &str, dir: &str) -> Result<(), RpcError> {
        self.shared
            .rail()
            .update_ci_link(crate::rail::agent_id(id)?, |link| {
                link.dir = Some(dir.to_owned());
            })?;
        Ok(())
    }

    pub fn ci_link_of(&self, id: &str) -> Result<Option<CiLink>, RpcError> {
        let Ok(id) = crate::rail::agent_id(id) else {
            return Ok(None);
        };
        Ok(self.shared.rail().ci_link(id)?)
    }

    pub fn decide_slot(&self) -> crate::claude_code::DecideSlot {
        self.shared.decide.clone()
    }

    pub fn ci_stop_slot(&self) -> CiStopSlot {
        self.shared.ci_stops.clone()
    }

    pub(crate) async fn stop_ci(&self, ctx: &Ctx, id: &str, link: &CiLink) -> Result<(), RpcError> {
        self.shared.guard_reach(&ctx.actor, id, false)?;
        let stops = self
            .shared
            .ci_stops
            .0
            .get()
            .ok_or_else(|| RpcError::internal("no Daemon stops a CI Agent"))?;
        stops.stop(ctx, link).await?;
        self.shared.show_ci_status(id, Kind::Done, "stopped");
        Self::touch_rail(ctx, id)
    }
}
