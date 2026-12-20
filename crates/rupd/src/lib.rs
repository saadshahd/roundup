//! The Daemon: every other part of roundup is a client of it.
//! It owns the connection loop, the module router, the event bus and the Provenance log.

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
mod waits;
mod wake;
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
    me: std::sync::OnceLock<std::sync::Weak<Daemon>>,
    /// EP1: the secret this start wrote to the App's stdout; unset when no App started it.
    attest_secret: std::sync::OnceLock<Vec<u8>>,
    /// H7200b: handoffs whose caller ends after its reply.
    handoffs: parking_lot::Mutex<Vec<handoff::Pending>>,
    /// CC1: each Agent's latest context size, and the Agents mid hand-off.
    context: Arc<context_handoff::ContextWatch>,
    reports: route::marks::Marks,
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
    /// LH19, LH20: what each Agent made for the user.
    made: Arc<made::Made>,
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
                    self.agents.rail_name(&conn.actor.id)?
                } else {
                    conn.actor.id.clone()
                },
                self.agents.rail_name(&id)?
            )));
        }
        // A8645g: the pin is on the row alone, which no Terminal event writes.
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
        let spare = self.agents.note_shutdown(by);
        // DCR1: record the Jobs this quit cuts off before any program ends.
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
pub mod test_support {
    pub fn report_delivery(
        instructions: &contracts::agent::Instructions,
        attempt: Option<&str>,
        named: &str,
    ) -> Result<contracts::agent::InstructionDelivery, rpc::RpcError> {
        crate::evidence::report_delivery(instructions, attempt, named)
    }

    pub fn record_report(daemon: &super::Daemon, id: &str, attempt: &str) {
        record_keyed_report(daemon, id, attempt, "k", "done").unwrap();
    }

    pub fn reports_of(daemon: &super::Daemon, id: &str) -> usize {
        daemon
            .sender
            .get()
            .unwrap()
            .result_reports(id)
            .unwrap()
            .len()
    }

    pub fn record_keyed_report(
        daemon: &super::Daemon,
        id: &str,
        attempt: &str,
        key: &str,
        result: &str,
    ) -> Result<(), String> {
        let report = serde_json::from_value(serde_json::json!({
            "order_revision": null, "report": "", "attempt": attempt, "home": null,
            "author": {"kind":"agent","id":id,"parent":null},
            "request": {"project":"p","id":id,"key":key,"delivery":"1",
                "target":{"id":"t","revision":"1"},"output":{"project":"p","id":"d"},
                "result":result,"next":"","state":"reported",
                "check":{"kind":"unsupported","source":"s"}},
            "instruction": {"revision":"1","agent":id,"workstream":null,"kind":"message","message":1,"text":"t"},
            "publication": {"project":"p","id":"d","maker":{"kind":"agent","id":id,"parent":null},
                "maker_name":"m","home":null,"title":"t","published_at":0,
                "target":{"kind":"file","path":"x","revision":1,"length":1,"sha256":"s"}},
        }))
        .unwrap();
        daemon
            .sender
            .get()
            .unwrap()
            .record_result(report)
            .map(drop)
            .map_err(|e| format!("{e:?}"))
    }

    use super::*;
    pub use terminal::test_core;
    /// TF8931e: serve in-memory Terminal output on `socket` as binary frames; see `output::serve_memory`.
    pub async fn serve_memory_output(
        socket: tokio::net::UnixStream,
        outputs: Vec<(String, mpsc::Receiver<terminal::Output>)>,
    ) -> io::Result<()> {
        output::serve_memory(socket, outputs).await
    }

    /// MC59b, MC59c: the test-support core's command isolated to `home` and `session` (`env_clear()`,
    /// `HOME`, `HC_SESSION`, and `PATH` only), so test harnesses can end their scratch core
    /// without reaching the user's live core (MC57).
    pub fn core_command(
        home: &Path,
        session: &str,
        path: &std::ffi::OsStr,
        args: &[&str],
    ) -> rpc::busy::Command {
        assert!(
            !session.is_empty() && session != "roundup",
            "test core session must be isolated, got {session:?}"
        );
        let mut command = rpc::busy::command(terminal::test_core().expect("no test core"));
        command
            .env_clear()
            .env("HOME", home)
            .env("HC_SESSION", session)
            .env("PATH", path)
            .args(args)
            .stderr(std::process::Stdio::null());
        command
    }

    use async_trait::async_trait;
    use contracts::agent::{Inbox, RailNode};
    use contracts::{Kind, Status};
    use parking_lot::Mutex;

    #[derive(Default)]
    pub struct ReplyState {
        bus: Bus,
        pub messages: std::sync::OnceLock<std::sync::Weak<messages::Messages>>,
        pub nodes: Mutex<Vec<RailNode>>,
        pub entries: Mutex<Vec<(String, u32, String, String)>>,
        pub written: tokio::sync::Notify,
        pub terminal_writes: Mutex<usize>,
    }

    #[async_trait]
    impl Module for ReplyState {
        fn namespaces(&self) -> &'static [&'static str] {
            &["rail", "agent", "terminal"]
        }
        async fn call(&self, _: &Ctx, method: &str, _: Value) -> Result<Value, RpcError> {
            match method {
                "rail.tree" => rpc::reply(&*self.nodes.lock()),
                "agent.channelUp" => Ok(Value::Null),
                "terminal.write" => {
                    *self.terminal_writes.lock() += 1;
                    Ok(Value::Null)
                }
                _ => Err(RpcError::method_not_found(method)),
            }
        }
    }
    #[async_trait]
    impl agents::RailRead for ReplyState {
        fn tree(&self) -> Result<Vec<RailNode>, RpcError> {
            Ok(self.nodes.lock().clone())
        }
    }
    #[async_trait]
    impl messages::NoteInbox for ReplyState {
        async fn check(&self, _: &str) -> Inbox {
            Inbox::Ok
        }
        fn write(
            &self,
            id: &str,
            notes: &[agents::claude_code::inbox::Entry],
        ) -> Result<(), Inbox> {
            self.entries.lock().extend(
                notes
                    .iter()
                    .map(|n| (id.into(), n.id, n.from.clone(), n.text.clone())),
            );
            self.written.notify_one();
            Ok(())
        }
    }
    impl ReplyState {
        pub fn status(&self, id: &str, kind: Kind) {
            let mut nodes = self.nodes.lock();
            let node = nodes.iter_mut().find(|n| n.id == id).unwrap();
            node.door_mut().unwrap().status = Some(Status {
                kind,
                label: String::new(),
                since: 0,
                finished: "0".into(),
                waiting: None,
            });
            let revision = node.status_revision().unwrap().next();
            if let Some(door) = node.door_mut() {
                door.status_revision = revision;
            }
            let event = contracts::agent::StatusEvent {
                end: None,
                ended: false,
                id: id.into(),
                attempt: node.attempt().unwrap(),
                status_revision: node.status_revision().unwrap(),
                status: node.status().cloned().unwrap(),
            };
            drop(nodes);
            self.bus.emit(
                Actor::daemon(),
                contracts::EventData::AgentStatus(Box::new(event)),
            );
        }
    }

    /// A Daemon over `data` whose Agents launch `launcher` and read `clock` for stall timing.
    pub fn daemon_with_clock(
        project: &Path,
        data: &Path,
        launcher: agents::claude_code::Launcher,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
    ) -> (Daemon, Watchers) {
        assert!(data.is_absolute(), "test data directory must be absolute");
        Daemon::open_stores(project, data, Observers::default(), |own| {
            own.with_launcher_for_test(launcher).with_clock(clock)
        })
        .unwrap()
    }

    pub fn daemon_with_messages_fault(
        project: &Path,
        data: &Path,
        launcher: agents::claude_code::Launcher,
        clock: impl Fn() -> i64 + Send + Sync + 'static,
        fault: &str,
    ) -> (Daemon, Watchers) {
        assert!(data.is_absolute(), "test data directory must be absolute");
        let observers = Observers {
            messages_fault: Some(fault.to_owned()),
            ..Observers::default()
        };
        Daemon::open_stores(project, data, observers, |own| {
            own.with_launcher_for_test(launcher).with_clock(clock)
        })
        .unwrap()
    }

    /// A Daemon over `data` whose links side call asks `model` instead of the vendor's, and the
    /// Bus its Agents emit on.
    pub fn daemon_with_links(
        project: &Path,
        data: &Path,
        launcher: agents::claude_code::Launcher,
        model: impl agents::LinksModel + 'static,
    ) -> (Daemon, Watchers, Bus) {
        assert!(data.is_absolute(), "test data directory must be absolute");
        let bus = Bus::new();
        let agents_bus = bus.clone();
        let (daemon, watchers) = Daemon::open_stores(project, data, Observers::default(), |_| {
            let terminals = Arc::new(terminal::Terminals::open(data, bus.clone()).unwrap());
            agents::Agents::open_in(
                project,
                data,
                bus,
                terminals,
                launcher,
                agents::worktree::Git::from_env(),
                agents::Quiet::default().shared(),
            )
            .unwrap()
            .with_links_model(model)
        })
        .unwrap();
        (daemon, watchers, agents_bus)
    }

    /// Open stores before entering Tokio so background readers see the configured modules.
    pub fn reply_daemon(dir: &Path, door: bool) -> (Daemon, Watchers, Arc<ReplyState>) {
        let (daemon, watchers, state, _) =
            reply_daemon_with(dir, door, Arc::new(|| 1000), Arc::new(|_| Ok(())));
        (daemon, watchers, state)
    }

    /// `reply_daemon` on a chosen Messages clock and fault hook, returning its Messages and
    /// starting no watcher (the caller holds them), so a test runs `push_changes` on them itself. A Project reopened on
    /// the same `dir` keeps its stored accounting.
    pub fn reply_daemon_with(
        dir: &Path,
        door: bool,
        clock: messages::Clock,
        fault: messages::Fault,
    ) -> (Daemon, Watchers, Arc<ReplyState>, Arc<messages::Messages>) {
        let dir = dir.to_path_buf();
        let (mut daemon, watchers) =
            std::thread::spawn(move || Daemon::open_in(&dir, &dir).unwrap())
                .join()
                .unwrap();
        let state = Arc::new(ReplyState {
            bus: daemon.bus.clone(),
            ..Default::default()
        });
        for id in ["1", "2"] {
            let node: RailNode = serde_json::from_value(json!({
            "id":id,"kind":if door && id == "1" {"workstream"} else {"agent"},"name":id,"parent":null,"order":0,
            "status":{"kind":"working","label":"","since":0,"finished":"0"},"attempt":"1","status_revision":"1",
            "terminal_id":format!("t-{id}"),"worktree":null,"can_resume":false,"yolo":false,
            "channel":null,"stray":[],"model":null,"effort":null,"work":null,"auto":false
        })).unwrap();
            // Publication authorization reads maker identity from the authoritative Project store.
            let db = rusqlite::Connection::open(daemon.project.join("project.db")).unwrap();
            db.execute(
                "INSERT OR IGNORE INTO nodes(id,kind,name,ord) VALUES(?1,?2,?1,0)",
                rusqlite::params![
                    id,
                    if door && id == "1" {
                        "workstream"
                    } else {
                        "agent"
                    }
                ],
            )
            .unwrap();
            state.nodes.lock().push(node);
        }
        let messages = Arc::new(
            messages::Messages::open_with(
                &daemon.project,
                daemon.bus.clone(),
                state.clone(),
                messages::Env {
                    touches: daemon.touches.clone(),
                    clock,
                    fault,
                },
            )
            .unwrap(),
        );
        messages.set_inbox(state.clone());
        assert!(state.messages.set(Arc::downgrade(&messages)).is_ok());
        messages.listen();
        daemon.register(messages.clone());
        daemon.register(state.clone());
        daemon.rail = state.clone();
        (daemon, watchers, state, messages)
    }
}
