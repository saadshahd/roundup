use std::sync::{Arc, Weak};

use agents::{CiAgent, CiLink};
use contracts::Actor;
use rpc::{Ctx, RpcError};

use super::node::node_id;
use crate::Daemon;
use crate::github_channel::{CiRail, Shown};

const CI_COLS: u16 = 120;
const CI_ROWS: u16 = 40;

pub(crate) struct OnRail<'a>(pub(crate) &'a Daemon);

#[async_trait::async_trait]
impl CiRail for OnRail<'_> {
    async fn show(&self, ctx: &Ctx, shown: &Shown) -> Result<(), RpcError> {
        let dir = shown
            .holder
            .id
            .strip_prefix("ext:")
            .filter(|dir| node_id(dir) == shown.holder.id);
        let ci = CiAgent {
            agent: &shown.agent,
            hold: &shown.hold,
            todo: shown.todo,
            dir: dir.unwrap_or_default(),
            place: shown.place.clone(),
        };
        let status = shown
            .status
            .as_ref()
            .map(|(kind, label)| (*kind, label.as_str()));
        let (node, _) = self.0.agents.ci_agent(ctx, &ci, status).await?;
        if let Some(bytes) = &shown.terminal {
            let terminals = &self.0.terminals;
            let id = match node.terminal_id() {
                Some(id) => id,
                None => {
                    let id = terminals.open_read_only(&node.id, CI_COLS, CI_ROWS)?;
                    self.0.agents.attach_ci_terminal(ctx, &node.id, &id).await?;
                    id
                }
            };
            terminals.append(&id, bytes)?;
        }
        if let Some(list) = &shown.commands {
            self.0.agents.set_ci_commands(&node.id, list.clone());
        }
        if let Some(dir) = dir {
            self.0.extensions.placed(node.id.clone(), dir);
            self.0.agents.set_ci_dir(&node.id, dir).await?;
        }
        Ok(())
    }
}

pub(crate) struct Stops(pub(crate) Weak<Daemon>);

#[async_trait::async_trait]
impl agents::CiStops for Stops {
    async fn stop(&self, ctx: &Ctx, link: &CiLink) -> Result<(), RpcError> {
        let daemon: Arc<Daemon> = self
            .0
            .upgrade()
            .ok_or_else(|| RpcError::internal("roundup is closing"))?;
        let current = daemon
            .todos
            .lease(link.todo)?
            .is_some_and(|lease| lease.hold.to_string() == link.hold);
        if current {
            daemon
                .todos
                .set_owner(ctx, link.todo, Some(Actor::user()))
                .await?;
            daemon.extensions.tell_notices(&daemon).await;
        }
        Ok(())
    }
}
