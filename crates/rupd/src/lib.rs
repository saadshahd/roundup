#![cfg_attr(test, allow(clippy::disallowed_methods, clippy::disallowed_types))]

mod actions;
mod ask_holds;
mod attention;
#[cfg(test)]
mod attest_tests;
mod auto;
#[cfg(test)]
mod auto_tests;
pub mod bridge;
mod builtin;
mod call_it_a_day;
mod card_asks;
#[cfg(test)]
mod cb8787_tests;
mod churn;
pub mod ci;
pub mod ci_notes;
mod config;
mod connection;
mod context;
mod context_handoff;
mod contract_handlers;
#[cfg(test)]
mod contract_tests;
pub mod daemon_log;
pub mod data;
#[cfg(test)]
mod dcl5_tests;
mod deliverables;
#[cfg(test)]
mod describe_tests;
mod digest;
pub mod drain;
mod event_log;
mod evidence;
mod extensions;
mod facts;
mod feedback;
mod field;
mod fork;
#[cfg(test)]
mod fork_tests;
mod github;
pub mod github_channel;
pub mod github_send;
mod github_token;
#[cfg(test)]
mod group_tests;
mod handoff;
#[cfg(test)]
mod hd8493_tests;
mod hot;
mod idle_end;
#[cfg(test)]
mod ise8838_tests;
mod link;
mod load;
mod machine_install;
mod machines;
mod made;
mod memory_guard;
#[cfg(test)]
mod naming_tests;
mod observers;
#[cfg(test)]
pub(crate) mod oc8734_tests;
mod open;
mod output;
mod owner_told;
mod phone;
#[cfg(test)]
mod ping_tests;
mod pr_checks;
mod pr_watch;
mod program_status;
mod queue;
mod rail_index;
mod rail_move;
mod removal;
mod resources;
mod restart;
mod resume;
mod route;
#[cfg(test)]
mod rt8881_tests;
mod selectors;
mod settlement;
mod settlement_clear;
pub mod share;
mod ssh_hosts;
mod start;
#[cfg(test)]
mod storage_tests;
#[cfg(test)]
mod u6243_tests;
#[cfg(test)]
mod u9569_tests;

mod kill;
mod quota_route;
mod resume_turn;
mod rewind;
mod search;
mod todo_pr;
mod todo_refs;
mod unread;
mod waits;
mod wake;
mod watchdog;
mod workstream_state;

use connection::{Frame, failure};
pub use connection::{SOCKET_CHECK, accept, keep_bound, serve};
pub use extensions::touched;
pub use observers::Observers;
use observers::{
    messages_env, overview_read_observer, resume_effect_observer, steer_effect_observer,
    terminal_exit_observer, terminal_input_observer,
};
pub use open::Watchers;
pub use phone::SignedIn;
pub use ssh_hosts::ssh_hosts;
pub use start::start;
use std::collections::HashMap;
use std::io;
use std::path::Path;
use std::sync::Arc;

use contracts::agent::NodeId;
use contracts::terminal::TerminalInfo;
use contracts::{Actor, ActorKind};
use provenance::Touches;
use rpc::{Bus, Ctx, Module, OpenError, RpcError, code};
use serde_json::{Value, json};
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::{UnixListener, UnixStream};
use tokio::sync::mpsc;

const STOP_ROUNDS: usize = 5;

pub struct Daemon {
    naming: Arc<parking_lot::Mutex<rusqlite::Connection>>,
    modules: HashMap<&'static str, Arc<dyn Module>>,
    bus: Bus,
    todos: Arc<todos::Todos>,
    pads: Arc<pads::Pads>,
    project: std::path::PathBuf,
    project_key: String,
    data_dir: std::path::PathBuf,
    touches: Arc<Touches>,
    digests: Arc<messages::digest::Seen>,
    sender: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    restarting: tokio::sync::Mutex<()>,
    me: std::sync::OnceLock<std::sync::Weak<Daemon>>,
    attest_secret: std::sync::OnceLock<Vec<u8>>,
    handoffs: parking_lot::Mutex<Vec<handoff::Pending>>,
    unread: unread::Unread,
    started_ms: i64,
    context: Arc<context_handoff::ContextWatch>,
    reports: route::marks::Marks,
    queue: Arc<queue::Memory>,
    guests: route::guest::GuestRoster,
    opened: share::guest::open::Opened,
    share: std::sync::OnceLock<Arc<share::Share>>,
    auto: auto::Auto,
    rail_told: Arc<workstream_state::Tell>,
    observers: Observers,
    wake_gate: Arc<tokio::sync::Mutex<wake::Gate>>,
    wake_notify: Arc<tokio::sync::Notify>,
    agents: Arc<agents::Agents>,
    rail: Arc<dyn agents::RailRead>,
    terminals: Arc<terminal::Terminals>,
    program_statuses: Arc<program_status::Statuses>,
    resources: resources::Sampler,
    publications: Arc<deliverables::Publications>,
    made: Arc<made::Made>,
    pr_watches: Arc<pr_watch::PrWatches>,
    prompt_effect_gate: Option<std::path::PathBuf>,
    actions: actions::Answerer,
    extensions: extensions::Host,
    ask_extensions: agents::ExtensionSlot,
    config: config::Config,
    machine_core: machines::Core,
    bridges: bridge::Bridges,
    phone: std::sync::OnceLock<Arc<phone::Phone>>,
    refused: Arc<parking_lot::Mutex<Vec<contracts::guard::Program>>>,
}

#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Orphan {
    TodoHome(u32),
    TodoOwner(u32),
    PadHome(String),
}

fn worktrees_of(
    nodes: &[contracts::agent::RailNode],
) -> std::collections::HashMap<String, std::path::PathBuf> {
    nodes
        .iter()
        .filter_map(|node| {
            let worktree = node.worktree()?;
            Some((
                node.base.id.clone(),
                std::path::PathBuf::from(worktree.path),
            ))
        })
        .collect()
}

fn working_in(
    running: &[(String, u32)],
    nodes: &[contracts::agent::RailNode],
) -> Vec<(String, u32)> {
    let working: std::collections::HashSet<&str> = nodes
        .iter()
        .filter(|node| {
            node.status()
                .is_some_and(|status| status.kind == contracts::Kind::Working)
        })
        .map(|node| node.base.id.as_str())
        .collect();
    running
        .iter()
        .filter(|(id, _)| working.contains(id.as_str()))
        .cloned()
        .collect()
}

pub(crate) fn orphans(
    rail: &[contracts::agent::RailNode],
    todos: &[contracts::todo::Todo],
    pads: &[contracts::pad::Pad],
) -> Vec<Orphan> {
    let on_rail: std::collections::HashSet<&str> =
        rail.iter().map(|node| node.id.as_str()).collect();
    let gone = |id: &String| !on_rail.contains(id.as_str());
    let mut out: Vec<Orphan> = todos
        .iter()
        .filter(|todo| todo.home.as_ref().is_some_and(gone))
        .map(|todo| Orphan::TodoHome(todo.id))
        .collect();
    let mut owners: Vec<u32> = todos
        .iter()
        .filter(|todo| {
            todo.owner
                .as_ref()
                .is_some_and(|owner| owner.kind == ActorKind::Agent && gone(&owner.id))
        })
        .map(|todo| todo.id)
        .collect();
    owners.sort_unstable();
    out.extend(owners.into_iter().map(Orphan::TodoOwner));
    out.extend(
        pads.iter()
            .filter(|pad| pad.home.as_ref().is_some_and(gone))
            .map(|pad| Orphan::PadHome(pad.name.clone())),
    );
    out
}

#[derive(Clone)]
pub struct Conn {
    actor: Actor,
    attested: bool,
    settings_granted: bool,
    guest: Option<route::guest::Session>,
    peer: Option<u32>,
    peer_key: Option<String>,
    events: mpsc::UnboundedSender<Frame>,
    output: Option<output::Port>,
}

impl Daemon {
    async fn reset_orphans(&self) -> Result<(), RpcError> {
        let rail = self.rail().await?;
        let todos = self.todos.list_all()?;
        let pads = self.pads.list_all()?;
        let ctx = self.ctx(Actor::daemon());
        for orphan in orphans(&rail, &todos, &pads) {
            match orphan {
                Orphan::TodoHome(id) => {
                    self.todos.set_home(&ctx, id, None).await?;
                }
                Orphan::TodoOwner(id) => {
                    self.todos.set_owner(&ctx, id, None).await?;
                }
                Orphan::PadHome(name) => {
                    self.pads.set_home(&ctx, &name, None).await?;
                }
            }
        }
        Ok(())
    }

    async fn project_resources(
        &self,
        _conn: &mut Conn,
        params: contracts::agent::NodeId,
    ) -> Result<contracts::project::AgentResources, RpcError> {
        let Some(pid) = self
            .agents
            .running_programs()
            .into_iter()
            .find_map(|(id, pid)| (id == params.id).then_some(pid))
        else {
            return Err(RpcError::not_found("a running Agent"));
        };
        let nodes = self.rail().await?;
        let worktrees = worktrees_of(&nodes);
        let now = self
            .resources
            .sample(
                &[(params.id.clone(), pid)],
                &worktrees,
                resources::DiskRead::Walk(&params.id),
            )
            .await;
        let agent = now
            .agents
            .into_iter()
            .find(|agent| agent.id == params.id)
            .ok_or_else(|| RpcError::not_found("a running Agent"))?;
        self.resources.record(&agent);
        Ok(agent)
    }

    pub(crate) fn has_working_agent(&self) -> bool {
        let running = self.agents.running_programs();
        if running.is_empty() {
            return false;
        }
        let Ok(nodes) = self.rail.tree() else {
            return false;
        };
        !working_in(&running, &nodes).is_empty()
    }

    pub(crate) async fn push_resource_changes(&self) {
        let running = self.agents.running_programs();
        if running.is_empty() {
            return;
        }
        let Ok(nodes) = self.rail().await else {
            return;
        };
        let working = working_in(&running, &nodes);
        if working.is_empty() {
            return;
        }
        let worktrees = worktrees_of(&nodes);
        let now = self
            .resources
            .sample(&working, &worktrees, resources::DiskRead::AsWalked)
            .await;
        for id in self.resources.changed(&now) {
            self.bus
                .emit(contracts::Actor::daemon(), self.resources_changed(id));
        }
    }

    async fn rail(&self) -> Result<Vec<contracts::agent::RailNode>, RpcError> {
        self.rail.tree()
    }

    async fn awareness(
        &self,
        conn: &Conn,
        NodeId { id }: NodeId,
    ) -> Result<(contracts::agent::Context, Vec<contracts::agent::RailNode>), RpcError> {
        let rail = Arc::clone(&self.rail);
        let (nodes, todos) = data::blocking(self.data_dir.join("project.db"), move |db| {
            Ok(rail
                .tree()
                .and_then(|nodes| Ok((nodes, todos::Todos::list_through(db)?))))
        })
        .await
        .map_err(RpcError::internal)??;
        let caller = (conn.actor.kind == ActorKind::Agent).then_some(conn.actor.id.as_str());
        let mut context = context::compose_as(caller, &nodes, &todos, &id)?;
        let allowed = match conn.actor.kind {
            ActorKind::User => true,
            ActorKind::Agent => conn.actor.id == id,
            ActorKind::Ext | ActorKind::Guest => false,
        };
        if !allowed {
            return Err(RpcError::forbidden(format!(
                "{} may not read the Context of {}",
                if conn.actor.kind == ActorKind::Agent {
                    self.agents.rail_name(&conn.actor.id)?
                } else {
                    conn.actor.id.clone()
                },
                self.agents.rail_name(&id)?
            )));
        }
        context.this.pin = self.agents.pin(&id)?;
        Ok((context, nodes))
    }

    async fn agent_context(
        &self,
        conn: &mut Conn,
        id: NodeId,
    ) -> Result<contracts::agent::Context, RpcError> {
        Ok(self.awareness(conn, id).await?.0)
    }

    async fn agent_brief(
        &self,
        conn: &mut Conn,
        id: NodeId,
    ) -> Result<contracts::agent::Brief, RpcError> {
        let NodeId { id } = id;
        let (context, nodes) = self.awareness(conn, NodeId { id: id.clone() }).await?;
        let settings = data::read_naming(&self.naming.lock()).map_err(RpcError::internal)?;
        let text = context::naming(
            context::text(&nodes, &context),
            &settings,
            self.agents.naming_settled(&id),
            self.agents.user_named(&id),
            nodes
                .iter()
                .any(|node| node.id == id && node.kind() == contracts::agent::NodeKind::Workstream),
        );
        Ok(contracts::agent::Brief {
            stdout: agents::claude_code::session_start_context(&text),
        })
    }

    async fn agent_skills(
        &self,
        _conn: &mut Conn,
        NodeId { id }: NodeId,
    ) -> Result<contracts::agent::Skills, RpcError> {
        let node = self
            .rail()
            .await?
            .into_iter()
            .find(|node| node.id == id)
            .ok_or_else(|| RpcError::not_found("an Agent that is gone"))?;
        let cwd = node
            .worktree()
            .map_or_else(|| self.project.clone(), |tree| tree.path.into());
        let home = self.observers.home.clone().unwrap_or_default();
        let skills = agents::claude_code::skills(&home, &cwd, &self.project);
        Ok(contracts::agent::Skills { skills })
    }

    async fn agent_digest(
        &self,
        conn: &mut Conn,
        NodeId { id }: NodeId,
    ) -> Result<contracts::agent::Digest, RpcError> {
        let state = self.reader().load_state().await?;
        Ok(self.digests.ask_state(&conn.actor, &id, &state)?)
    }

    fn ctx(&self, actor: Actor) -> Ctx {
        Ctx {
            actor,
            bus: self.bus.clone(),
            touches: Arc::clone(&self.touches),
        }
    }

    pub fn set_share(&self, share: Arc<share::Share>) {
        let _ = self.share.set(share);
    }

    #[must_use]
    pub fn with_extensions(mut self, dir: &Path) -> Self {
        self.extensions = extensions::Host::new(dir.to_path_buf());
        self
    }

    #[must_use]
    pub fn with_bundled_extensions(mut self, folder: &Path, node: Option<&Path>) -> Self {
        self.extensions
            .bundle(folder.to_path_buf(), node.map(Path::to_path_buf));
        self
    }

    #[must_use]
    pub fn with_config(mut self, dir: &Path) -> Self {
        self.config = config::Config::new(dir.to_path_buf());
        self
    }

    pub fn subscribe(&self) -> (rpc::Live, usize) {
        (self.bus.subscribe(), self.bus.capacity())
    }

    pub async fn stop_terminals(&self) -> Result<(), RpcError> {
        self.stop_terminals_by(contracts::agent::EndedBy::AppQuit)
            .await
    }

    pub async fn stop_terminals_by(&self, by: contracts::agent::EndedBy) -> Result<(), RpcError> {
        let spare = self.agents.note_shutdown(by);
        if let Some(messages) = self.sender.get() {
            let marked = self.agents.mark_cut_off(|id| {
                Ok(messages
                    .result_reports(id)?
                    .into_iter()
                    .map(|report| report.attempt)
                    .collect())
            });
            if let Err(err) = marked {
                log::warn!("rupd: could not record cut-off Jobs: {}", err.message);
            }
        }
        if let Err(err) = self.agents.exit_running(&spare).await {
            log::warn!(
                "rupd: could not end Agents through their own exit: {}",
                err.message
            );
        }
        for _ in 0..STOP_ROUNDS {
            if self.stop_running_terminals(&spare).await? == 0 {
                return Ok(());
            }
        }
        Err(RpcError::internal(format!(
            "terminals were still being spawned after {STOP_ROUNDS} rounds of stopping"
        )))
    }

    async fn stop_running_terminals(
        &self,
        spare: &std::collections::HashSet<String>,
    ) -> Result<usize, RpcError> {
        let terminals = self
            .modules
            .get("terminal")
            .ok_or_else(|| RpcError::internal("terminal module is not registered"))?;
        let listed = terminals
            .call(&self.ctx(Actor::daemon()), "terminal.list", Value::Null)
            .await?;
        let infos: Vec<TerminalInfo> =
            serde_json::from_value(listed).map_err(RpcError::internal)?;
        let mut set = tokio::task::JoinSet::new();
        for info in infos
            .into_iter()
            .filter(|info| info.running && !spare.contains(&info.id))
        {
            let terminals = Arc::clone(terminals);
            let ctx = self.ctx(Actor::daemon());
            set.spawn(async move {
                terminals
                    .call(&ctx, "terminal.kill", json!({ "id": info.id }))
                    .await
            });
        }
        let mut stopped = 0;
        while let Some(joined) = set.join_next().await {
            match joined.map_err(RpcError::internal)? {
                Ok(_) => stopped += 1,
                Err(err) if err.code != code::NOT_FOUND => return Err(err),
                Err(_) => {}
            }
        }
        Ok(stopped)
    }
}

#[cfg(test)]
mod actions_tests;
#[cfg(test)]
mod boards_tests;
#[cfg(test)]
mod mc36_tests;
#[cfg(test)]
mod tests;

#[cfg(test)]
mod import_tests;

#[cfg(test)]
mod vendor_list_tests;

#[cfg(test)]
mod workstream_door;

#[cfg(test)]
mod concurrent_tests;
#[cfg(test)]
mod dcl2_tests;
#[cfg(test)]
mod search_tests;
#[cfg(test)]
mod todo_deletion_tests;

#[cfg(test)]
fn test_daemon(dir: &Path) -> Result<Daemon, OpenError> {
    assert!(dir.is_absolute(), "test data directory must be absolute");
    Daemon::open(dir).map(|(daemon, _)| daemon)
}

#[cfg(test)]
fn test_daemon_with_agents(
    dir: &Path,
    configure: impl FnOnce(agents::Agents) -> agents::Agents,
) -> Result<Daemon, OpenError> {
    assert!(dir.is_absolute(), "test data directory must be absolute");
    Daemon::open_stores_idle(dir, dir, configure)
}

#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
pub mod test_support;
