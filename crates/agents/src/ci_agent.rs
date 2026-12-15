//! HU14: a CI Agent is a Rail node with a `place` and no Terminal; a report of its run makes the
//! node once, and each Status Kind a report names is the node's Kind, as a local Agent's is.

use std::sync::{Arc, OnceLock};

use async_trait::async_trait;
use contracts::agent::{Ordinal, Place, RailNode, StatusEvent};
use contracts::{Actor, EventData, Kind, Status};
use rpc::{Ctx, RpcError};

use crate::Agents;
use crate::Shared;
use crate::rail::CiLink;

/// What the Daemon does when the user or an Agent stops a CI Agent: cancels its run and makes the
/// user the Todo's owner (HU14).
#[async_trait]
pub trait CiStops: Send + Sync {
    async fn stop(&self, ctx: &Ctx, link: &CiLink) -> Result<(), RpcError>;
}

/// Where the Daemon binds its `CiStops` once it can serve one.
#[derive(Clone, Default)]
pub struct CiStopSlot(Arc<OnceLock<Arc<dyn CiStops>>>);

impl CiStopSlot {
    pub fn bind(&self, stops: Arc<dyn CiStops>) {
        let _ = self.0.set(stops);
    }
}

/// One CI Agent as a report names it: `agent` is the `<run key>/<agent>` its reports carry.
pub struct CiAgent<'a> {
    pub agent: &'a str,
    pub hold: &'a str,
    pub todo: u32,
    /// The folder of the Extension that holds the Todo.
    pub dir: &'a str,
    pub place: Place,
}

impl Agents {
    /// HU14: the Rail node of `ci`, made on the first report that names it, and the Status
    /// `status` sets on it when the report has a Kind. Returns the node and whether it is new.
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
    /// HU35: keeps the `/` list the runner reported for CI Agent `id`, which `agent.commands` reads.
    pub fn set_ci_commands(&self, id: &str, list: Vec<contracts::agent::SessionCommand>) {
        self.shared
            .ci_commands
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .insert(id.to_owned(), list);
    }

    /// HU17: the read-only Terminal `terminal_id` is the Terminal of CI Agent `id`'s node.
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
    /// HU41: keeps the Extension folder `dir` that CI Agent `id` sits under, for after a restart.
    pub fn set_ci_dir(&self, id: &str, dir: &str) -> Result<(), RpcError> {
        self.shared
            .rail()
            .update_ci_link(crate::rail::agent_id(id)?, |link| {
                link.dir = Some(dir.to_owned());
            })?;
        Ok(())
    }

    /// HU32: the link of `id` when it names a CI Agent; `None` for any other id.
    pub fn ci_link_of(&self, id: &str) -> Result<Option<CiLink>, RpcError> {
        let Ok(id) = crate::rail::agent_id(id) else {
            return Ok(None);
        };
        Ok(self.shared.rail().ci_link(id)?)
    }

    pub fn decide_slot(&self) -> crate::claude_code::DecideSlot {
        self.shared.decide.clone()
    }

    /// Where the Daemon binds what a Stop on a CI Agent does.
    pub fn ci_stop_slot(&self) -> CiStopSlot {
        self.shared.ci_stops.clone()
    }

    /// HU14: Stop on CI Agent `id`, whose node holds `link`: the Daemon cancels its run and makes
    /// the user the Todo's owner, then the node reads `done`.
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
