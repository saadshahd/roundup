//! The Daemon: every other part of roundup is a client of it.
//! It owns the connection loop, the module router, the event bus and the Provenance log.

#![cfg_attr(test, allow(clippy::disallowed_methods, clippy::disallowed_types))]

mod actions;
mod acts;
mod ask_holds;
#[cfg(test)]
mod asl_tests;
mod attention;
#[cfg(test)]
mod attest_tests;
mod auto;
#[cfg(test)]
mod auto_tests;
mod bell;
pub mod bridge;
mod builtin;
mod call_it_a_day;
#[cfg(test)]
mod cb8787_tests;
mod choose;
mod churn;
pub mod ci;
pub mod ci_notes;
mod config;
mod connection;
mod context;
mod contract_handlers;
#[cfg(test)]
mod contract_tests;
pub mod create_conflict;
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
mod history;
mod hot;
mod idle_end;
#[cfg(test)]
mod ise8838_tests;
mod jobs;
mod link;
mod load;
mod mac_load;
mod mac_overload;
mod machine_install;
mod machines;
mod memory_guard;
#[cfg(test)]
mod naming_tests;
mod observers;
#[cfg(test)]
pub(crate) mod oc8734_tests;
mod open;
mod output;
#[cfg(test)]
mod own_write_tests;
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
mod search;
mod todo_pr;
mod todo_refs;
mod unread;
mod wait_end;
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

/// How many list-and-kill rounds shutdown makes before it gives up on a stream of new Terminals.
const STOP_ROUNDS: usize = 5;

pub struct Daemon {
    naming: Arc<parking_lot::Mutex<rusqlite::Connection>>,
    modules: HashMap<&'static str, Arc<dyn Module>>,
    bus: Bus,
    todos: Arc<todos::Todos>,
    pads: Arc<pads::Pads>,
    /// A31: the Project folder, where the Skills of an Agent with no Worktree are read.
    project: std::path::PathBuf,
    /// LK1: the Project's key, the name of its data folder (`data::project_data`).
    project_key: String,
    /// FK5977: this Project's data folder, `<data>/projects/<key>`.
    data_dir: std::path::PathBuf,
    touches: Arc<Touches>,
    /// B19: which Pads each Door's earlier digests already named.
    digests: Arc<messages::digest::Seen>,
    /// B21, B22: where a push is sent from, once `open` has made it.
    sender: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    restarting: tokio::sync::Mutex<()>,
    /// IA8643d: the Daemon itself, for the stops and deletions that run after a removal's reply.
    me: Arc<std::sync::OnceLock<std::sync::Weak<Daemon>>>,
    /// EP1: the secret this start wrote to the App's stdout; unset when no App started it.
    attest_secret: std::sync::OnceLock<Vec<u8>>,
    /// H7200b: handoffs whose caller ends after its reply.
    handoffs: parking_lot::Mutex<Vec<handoff::Pending>>,
    unread: unread::Unread,
    started_ms: i64,
    /// AR3: the Agents a quota reroute is moving.
    rerouting: Arc<parking_lot::Mutex<std::collections::HashSet<String>>>,
    reports: route::marks::Marks,
    unspooled: route::unspooled::Unspooled,
    /// A3196: what the Workstream Queue remembers between passes.
    queue: Arc<queue::Memory>,
    /// SH14: the Guests the owner accepted; a Guest call is served only while its row is here.
    guests: route::guest::GuestRoster,
    /// SH18: the Knocks this Mac opened as a Guest.
    opened: share::guest::open::Opened,
    /// SH12: the Share of this Daemon; unset in a build without the Tailcat sidecar.
    share: std::sync::OnceLock<Arc<share::Share>>,
    auto: auto::Auto,
    /// U6243a: the derived Rail values last told, shared with the watcher that tells them.
    rail_told: Arc<workstream_state::Tell>,
    observers: Observers,
    /// B41: serialises the decisions on Wake requests.
    wake_gate: Arc<tokio::sync::Mutex<wake::Gate>>,
    /// B56b: wakes the single Wake deadline timer when a request is added or changed.
    wake_notify: Arc<tokio::sync::Notify>,
    relist: Arc<ask_holds::Relist>,
    /// H21: knows the Agent behind a calling process.
    agents: Arc<agents::Agents>,
    /// Where the Daemon reads the Rail; the Agents, except in the Messages reply tests.
    rail: Arc<dyn agents::RailRead>,
    /// X14: where a connection's selected output streams come from.
    terminals: Arc<terminal::Terminals>,
    /// PS8: each Terminal's program status.
    program_statuses: Arc<program_status::Statuses>,
    /// D8: samples only inside `project.resources`.
    resources: resources::Sampler,
    publications: Arc<deliverables::Publications>,
    pr_watches: Arc<pr_watch::PrWatches>,
    /// An isolated observer pauses a guarded call before its effect; absent in production.
    prompt_effect_gate: Option<std::path::PathBuf>,
    /// NA6: the App that answers `action.list` and `action.run`.
    actions: actions::Answerer,
    /// UA1: the owner's Extensions, started once the socket is served.
    extensions: extensions::Host,
    /// EP19: where the Extension host is bound for the Asks sent to an Extension's Mode.
    ask_extensions: agents::ExtensionSlot,
    /// MC40, MC41: the owner's look and keys files.
    asks: std::sync::OnceLock<Arc<agents::Asks>>,
    config: config::Config,
    /// MC1: how a call reaches herdr-core; a connection opens only when a Machine method asks.
    machine_core: machines::Core,
    /// MC26: the one ssh bridge to each Machine.
    bridges: bridge::Bridges,
    /// PH1: the phone server, made when `start_phone` runs.
    phone: std::sync::OnceLock<Arc<phone::Phone>>,
    refused: Arc<parking_lot::Mutex<Vec<contracts::guard::Program>>>,
}

/// What `rail.remove` left dangling.
#[derive(Debug, PartialEq, Eq)]
pub(crate) enum Orphan {
    /// T13: a Todo whose Home left the Rail.
    TodoHome(u32),
    /// T17: a Todo whose owner Agent left the Rail.
    TodoOwner(u32),
    /// P12: a Pad whose Home left the Rail.
    PadHome(String),
}

/// RE9260: Worktree paths keyed by node id from a Rail snapshot.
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

/// RE9260: the subset of `running` whose Rail status is `working`.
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

/// Every Todo Home, then every Todo owner in id order, then every Pad Home that names a node
/// not on the Rail.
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

/// Per-connection state.
#[derive(Clone)]
pub struct Conn {
    actor: Actor,
    /// EP1: set by `app.attest` with the start's secret; never cleared.
    attested: bool,
    /// EP7: set only on the host's own connection for an Extension granted `agents.settings`; no
    /// socket client can set it, whatever `ext:` name it claims.
    settings_granted: bool,
    /// SH14: set once a member joins; every call then runs under `route::guest`'s table.
    guest: Option<route::guest::Session>,
    /// H21: the pid of the process on the other end, as the OS reports it.
    peer: Option<u32>,
    /// SH13: the Tailcat node key `rup share-pipe` named in its first line; such a connection
    /// serves `share.knock`, `share.prove` and `share.join` until it joins.
    peer_key: Option<String>,
    events: mpsc::UnboundedSender<Frame>,
    /// X14: where this connection's selected Terminal output goes; `None` for a call with no socket.
    output: Option<output::Port>,
}

impl Daemon {
    pub fn resync_view(&self) {
        self.agents.resync_view();
    }

    pub fn while_taking_runs(&self, work: impl FnOnce()) {
        self.agents.while_taking_runs(work);
    }

    /// T13, T17, P12: after `rail.remove`, the Todos and Pads it orphaned are put right, in the
    /// order `orphans` lists them.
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

    /// D8, RE9131, RE9260: the Resource use of one running Agent, reading only its process tree
    /// and walking only its Worktree. The Rail is read as the Daemon, so the call changes nothing
    /// and logs no Touch.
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

    /// RE9260: whether any running Agent currently has status `working`.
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

    /// RE9023, RE9260: sample working Agents only, then push `agent.resourcesChanged` for each
    /// whose numbers moved since last seen. Reads no process while every Agent is idle.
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

    /// E2, E3: the Context of an Agent, or its Brief. The Rail and the Todos are read as the
    /// Daemon, so the call changes nothing and logs no Touch.
    async fn awareness(
        &self,
        conn: &Conn,
        NodeId { id }: NodeId,
    ) -> Result<(contracts::agent::Context, Vec<contracts::agent::RailNode>), RpcError> {
        // A8473j: a write on `project.db` delays only this call's database work, never the runtime.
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
                    self.agents.rail_name(&conn.actor.id).await?
                } else {
                    conn.actor.id.clone()
                },
                self.agents.rail_name(&id).await?
            )));
        }
        // A8645g: the pin is on the row alone, which no Terminal event writes.
        context.this.pin = self.agents.pin(&id).await?;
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
        let settled = self.agents.naming_settled(&id).await;
        let user_named = self.agents.user_named(&id).await;
        let text = context::naming(
            context::text(&nodes, &context),
            &settings,
            settled,
            user_named,
            nodes
                .iter()
                .any(|node| node.id == id && node.kind() == contracts::agent::NodeKind::Workstream),
        );
        Ok(contracts::agent::Brief {
            stdout: agents::claude_code::session_start_context(&text),
        })
    }

    /// A31: the Skills of an Agent, or of a Workstream's Door, read from the vendor's folders at
    /// each call. The Rail is read as the Daemon, so the call changes nothing and logs no Touch.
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

    /// B19, B20: the digest of a Door's children. Everything is read as the user or the
    /// Daemon, so the call changes nothing and logs no Touch.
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

    /// SH12: serves `share.start` and `share.stop` through `share`; the first call wins.
    pub fn set_share(&self, share: Arc<share::Share>) {
        let _ = self.share.set(share);
    }

    /// Loads Extensions from `dir` instead of the Daemon's own default (UA1).
    #[must_use]
    pub fn with_extensions(mut self, dir: &Path) -> Self {
        self.extensions = extensions::Host::new(dir.to_path_buf());
        self
    }

    /// HU29: loads the Extensions that come with roundup from `folder`, run by `node` when given.
    #[must_use]
    pub fn with_bundled_extensions(mut self, folder: &Path, node: Option<&Path>) -> Self {
        self.extensions
            .bundle(folder.to_path_buf(), node.map(Path::to_path_buf));
        self
    }

    /// Reads `look.json` and `keys.json` from `dir` instead of the Daemon's own default (MC40).
    #[must_use]
    pub fn with_config(mut self, dir: &Path) -> Self {
        self.config = config::Config::new(dir.to_path_buf());
        self
    }

    /// Observe future events directly on this Daemon's global Bus, with its retained-event
    /// capacity. The caller controls reads: falling behind returns Tokio's structured
    /// `RecvError::Lagged`, without pausing producers or other subscribers. No forwarding
    /// queue is created. Dropping the receiver detaches only this observer.
    pub fn subscribe(&self) -> (rpc::Live, usize) {
        (self.bus.subscribe(), self.bus.capacity())
    }

    /// Stop every running Terminal's program, Agents' included, and return once none is running.
    /// Each Agent's Claude Code is first asked to end itself, so Claude Code counts the end as a
    /// clean one. A program that ignores SIGHUP is killed by the Terminal module's own kill step. A
    /// Terminal spawned while this runs is caught by the next round, up to [`STOP_ROUNDS`]; past
    /// that the caller gets an error rather than a loop that never ends.
    pub async fn stop_terminals(&self) -> Result<(), RpcError> {
        self.stop_terminals_by(contracts::agent::EndedBy::AppQuit)
            .await
    }

    pub async fn stop_terminals_by(&self, by: contracts::agent::EndedBy) -> Result<(), RpcError> {
        let spare = self.agents.note_shutdown(by).await;
        // DCR1: record the Jobs this quit cuts off before any program ends.
        if let Some(messages) = self.sender.get().map(Arc::clone) {
            let marked = self
                .agents
                .mark_cut_off(move |id| {
                    Ok(messages
                        .result_reports(id)?
                        .into_iter()
                        .map(|report| report.attempt)
                        .collect())
                })
                .await;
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

    /// One round: kill every Terminal listed as running, concurrently. Returns how many kills stopped a program; one that had already ended does not count.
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
            // A program that ended on its own between the list and the kill is already stopped.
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

// N7: keep in-process test launches at the audited composition root. Callers own
// the temporary data directory and must never fall back to the user's data.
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

/// Process-free domain fixture, using the existing lifecycle and inbox traits.
#[cfg(any(test, feature = "test-support"))]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing
)]
pub mod test_support;
