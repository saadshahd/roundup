use super::*;
use provenance::now_ms;

impl Agents {
    /// `project` is the Project folder and `dir` its data folder (N1). `bus` is for events no call
    /// caused. Claude Code is `ROUNDUP_CLAUDE_BIN` (default `claude`); `git` is whatever `PATH` finds.
    pub fn open(
        project: &Path,
        dir: &Path,
        bus: Bus,
        terminals: Arc<Terminals>,
        wiring: Arc<dyn Wiring>,
    ) -> Result<Self, OpenError> {
        Self::open_in(
            project,
            dir,
            bus,
            terminals,
            Launcher::from_env()?,
            worktree::Git::from_env(),
            wiring,
        )
    }

    /// Like `open_in`, with the Project folder taken as `dir`'s parent.
    pub fn open_with(
        dir: &Path,
        bus: Bus,
        terminals: Arc<Terminals>,
        launcher: Launcher,
        git: worktree::Git,
        wiring: Arc<dyn Wiring>,
    ) -> Result<Self, OpenError> {
        let project = dir.parent().unwrap_or(dir);
        Self::open_in(project, dir, bus, terminals, launcher, git, wiring)
    }

    pub fn open_in(
        project: &Path,
        dir: &Path,
        bus: Bus,
        terminals: Arc<Terminals>,
        launcher: Launcher,
        git: worktree::Git,
        wiring: Arc<dyn Wiring>,
    ) -> Result<Self, OpenError> {
        // FOP5978: `<fork>/fork.json` marks `<fork>/projects/<key>` as a Fork's data folder.
        let forked = dir
            .parent()
            .and_then(Path::parent)
            .is_some_and(|root| root.join("fork.json").is_file());
        if forked {
            let marker = dir.join("owners-cleared");
            if !marker.exists() {
                match std::fs::remove_dir_all(dir.join("owners")) {
                    Err(error) if error.kind() != std::io::ErrorKind::NotFound => {
                        return Err(OpenError::from(format!("clear owners: {error}")));
                    }
                    _ => {}
                }
                std::fs::write(&marker, "")
                    .map_err(|error| OpenError::from(format!("mark owners cleared: {error}")))?;
            }
        }
        let launcher = launcher.with_read_cache(dir);
        let db = dir.join(if dir.join("project.db").exists() {
            "project.db"
        } else {
            "agents.db"
        });
        let mut rail = rail::Rail::open(&db)?;
        git.keep_facts(&db);
        let enrolled = rail.get_prepared()?.enrolled;
        git.set_enrolled(&enrolled.iter().map(PathBuf::from).collect::<Vec<_>>());
        git.set_host(Arc::clone(&terminals) as Arc<dyn worktree::Machines>);
        git.set_machine(rail.get_machine()?);
        if forked {
            let brought = crate::brought::brought_agents(dir, &mut rail)?;
            let worktrees = brought
                .iter()
                .filter_map(|id| rail.node(rail::agent_id(id).ok()?).ok()?.worktree())
                .map(|worktree| PathBuf::from(worktree.path))
                .collect();
            rail.clear_auto_of(&brought)?;
            git.set_forked(brought, worktrees);
            terminals.launch_own_programs();
        }
        let recovery = git.bounded();
        // FOP5978d: a Fork's recovery would change Worktrees of the live Project folder.
        for preparation in rail.unfinished_closed()?.into_iter().filter(|_| !forked) {
            let source = preparation.source;
            if let Err(error) = crate::worktree_wiring::reconcile_closed(
                &mut rail, &recovery, project, dir, &launcher, &source,
            ) {
                log::warn!("agents: closed source {source}: {}; kept", error.message);
            }
        }
        for (source, copy) in rail.closed_copies()?.into_iter().filter(|_| !forked) {
            match launcher.finish_conversation(&copy) {
                Ok(()) => rail.release_closed_copy(&source)?,
                Err(error) => log::warn!(
                    "agents: closed source {source}: {}; ownership release deferred",
                    error.message
                ),
            }
        }
        for (node, plan, ready) in rail.provisioning()?.into_iter().filter(|_| !forked) {
            // Refused unpublished resources stay hidden and reserved, even when readiness
            // completed before interruption. Only source recovery may reclaim them.
            if rail
                .unfinished_closed()?
                .iter()
                .any(|preparation| preparation.agent == node.id)
            {
                continue;
            }
            let Some(plan) = plan else {
                log::warn!("agents: {}: {UNPROVEN}; kept", node.id);
                continue;
            };
            let (git, repo) = recovery.at(plan.worktree.location.as_ref(), project);
            let settled = if ready {
                git.finish(&repo, &plan).and_then(|()| {
                    Ok(rail.clear_provisioning_owner(crate::rail::agent_id(&node.id)?)?)
                })
            } else {
                git.recover(&repo, &plan).and_then(|()| {
                    crate::models::discard_launch(dir, &node.id).map_err(RpcError::internal)?;
                    if node.kind() == NodeKind::Agent {
                        Ok(rail.remove(crate::rail::agent_id(&node.id)?)?)
                    } else {
                        Ok(rail.clear_worktree(crate::rail::agent_id(&node.id)?)?)
                    }
                })
            };
            // G6: a record recovery refuses keeps its work and its row; the Project still opens.
            if let Err(error) = settled {
                log::warn!("agents: {}: {}; kept", node.id, error.message);
            }
        }
        let core = crate::core::Core::start(cfg!(test).then_some(crate::core::SLOW))
            .map_err(|error| OpenError::from(format!("start the core thread: {error}")))?;
        let agents = Self {
            shared: Arc::new_cyclic(|me| Shared {
                core,
                github: crate::github_fold::GithubFold::default(),
                git,
                project_dir: project.to_owned(),
                rail: Mutex::new(rail),
                runs: Mutex::new(HashMap::new()),
                door_lifecycle: tokio::sync::RwLock::new(()),
                bus,
                ci_stops: Default::default(),
                decide: launcher.decide_slot(),
                ci_commands: Default::default(),
                advice: Default::default(),
                ending: ending::State {
                    kill: Arc::clone(&terminals) as Arc<dyn KillsTerminals>,
                    lost: Default::default(),
                    continuing: Default::default(),
                },
                terminals,
                clock: Arc::new(|| now_ms().max(0)),
                shell: std::env::var_os("SHELL")
                    .map(|shell| shell.to_string_lossy().into_owned())
                    .filter(|shell| !shell.is_empty())
                    .unwrap_or_else(|| "/bin/sh".into()),
                mcp_env: std::env::var_os("ROUNDUP_MCP"),
                channel_wait: std::env::var_os("ROUNDUP_CHANNEL_WAIT").is_none_or(|v| v != "off"),
                posted: Default::default(),
                drafts: Default::default(),
                rail_view: rail_view::State::new(now_ms().max(0), dir.to_owned(), launcher.clone()),
                me: me.clone(),
                resume_effect: None,
                spares: Default::default(),
                worktree_holds: Default::default(),
                signals: Default::default(),
                owned_reads: Default::default(),
                pings: Default::default(),
                ping_lane: crate::lane::Lane::new(crate::lane::PINGS),
                steer_bound: events::bound_from_env("ROUNDUP_STEER_BOUND_MS", STEER_BOUND),
                receipt_bound: events::bound_from_env("ROUNDUP_RECEIPT_BOUND_MS", RECEIPT_BOUND),
                first_prompt_bound: events::bound_from_env(
                    "ROUNDUP_FIRST_PROMPT_BOUND_MS",
                    crate::FIRST_PROMPT_BOUND,
                ),
                order_pause: crate::ORDER_PAUSE,
                ready_bound: crate::MODE_READY_BOUND,
                first_note_repeat: events::bound_from_env(
                    "ROUNDUP_FIRST_NOTE_REPEAT_MS",
                    crate::FIRST_NOTE_REPEAT,
                ),
                first_note_cutoff: events::bound_from_env(
                    "ROUNDUP_FIRST_NOTE_CUTOFF_MS",
                    crate::FIRST_NOTE_CUTOFF,
                ),
                steer: crate::SteerSettings {
                    before_steer: None,
                    interrupt_bound: interrupt_bound_from_env(),
                },
                events: events::State::new(
                    channel_deadline_from_env(),
                    Arc::new(launcher.stop_judge()),
                    Arc::new(launcher.links_call()),
                ),
                scan: Scan::new(scan_interval_from_env()),
                wiring,
            }),
            dir: dir.to_owned(),
            launcher,
            forked,
            misconfigured: false,
        };
        agents.shared.start_sweeping();
        Ok(agents)
    }

    /// Supply the Terminal shutdown dependency before any Agents are shared.
    #[must_use]
    pub fn with_terminal_kills<F, Fut>(self, kill: F) -> Self
    where
        F: Fn(String) -> Fut + Send + Sync + 'static,
        Fut: std::future::Future<Output = Result<(), RpcError>> + Send,
    {
        struct Kills<F>(F);
        #[async_trait]
        impl<F, Fut> KillsTerminals for Kills<F>
        where
            F: Fn(String) -> Fut + Send + Sync,
            Fut: std::future::Future<Output = Result<(), RpcError>> + Send,
        {
            async fn kill(&self, id: &str) -> Result<(), RpcError> {
                (self.0)(id.to_owned()).await
            }
        }
        self.configure(|shared| shared.ending.kill = Arc::new(Kills(kill)))
    }

    /// LH2: the model the links side call asks, instead of the vendor's. Call it before the first
    /// call is made.
    #[must_use]
    pub fn with_links_model(self, model: impl crate::LinksModel + 'static) -> Self {
        self.configure(|shared| shared.events.links_model = Arc::new(model))
    }

    /// B6: observe a Resume's Terminal before recording its id, after recording it, and
    /// before cleanup (phases `claim`, `claimed`, `cleanup`). Runs without Agent locks on a
    /// blocking thread; a cleanup refusal leaves the Terminal untouched.
    #[must_use]
    pub fn with_resume_effect(
        self,
        observer: impl Fn(&str, &str) -> Result<(), RpcError> + Send + Sync + 'static,
    ) -> Self {
        self.configure(|shared| shared.resume_effect = Some(Arc::new(observer)))
    }

    /// RO3: run `hold` before each background read of a transcript overview, so an isolated
    /// observer can keep the reader pending while Daemon calls are made.
    #[must_use]
    pub fn with_overview_hold(self, hold: impl Fn() + Send + Sync + 'static) -> Self {
        self.configure(|shared| {
            shared.rail_view.launcher = shared.rail_view.launcher.clone().with_overview_hold(hold);
        })
    }

    /// Change a setting before any call has shared the Agents: the only holder of `shared` is
    /// `self`, plus its own `me`.
    pub(super) fn configure(mut self, set: impl FnOnce(&mut Shared)) -> Self {
        let mut shared = match Arc::try_unwrap(self.shared) {
            Ok(shared) => shared,
            Err(shared) => {
                self.shared = shared;
                self.misconfigured = true;
                return self;
            }
        };
        set(&mut shared);
        self.shared = Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        });
        self
    }

    /// WL8772a: make each new Worktree under `root`, outside its Project folder. Call it before
    /// the first call is made.
    #[must_use]
    pub fn with_worktree_root(self, root: PathBuf) -> Self {
        self.configure(|shared| shared.git = shared.git.clone().with_worktree_root(root))
    }

    /// Stamp Statuses and time Ticks by `clock`, milliseconds since the Unix epoch, instead of
    /// the system's. Call it before the first call is made.
    #[must_use]
    pub fn with_clock(self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.configure(|shared| {
            shared.clock = Arc::new(clock);
        })
    }

    /// H11: wait `bound` instead of `STEER_BOUND` for a Steer's `UserPromptSubmit`. Call it
    /// before the first call is made.
    #[must_use]
    pub fn with_steer_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.steer_bound = bound)
    }

    /// U7946a: leave a first prompt's `prepared` after `bound` instead of `FIRST_PROMPT_BOUND`.
    /// Call it before the first call is made.
    #[must_use]
    pub fn with_first_prompt_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.first_prompt_bound = bound)
    }

    /// A26b: whether a spawned Agent's first prompt waits for its `roundup` server's Channel. A fake
    /// `claude` starts no `rup mcp`, so a test that takes no Channel from it turns the wait off. Call
    /// it before the first call is made.
    #[must_use]
    pub fn with_channel_wait(self, wait: bool) -> Self {
        self.configure(|shared| shared.channel_wait = wait)
    }

    /// A7498a: wait `bound` instead of `RECEIPT_BOUND` for a first prompt's receipt after its Enter.
    /// Call it before the first call is made.
    #[must_use]
    pub fn with_receipt_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.receipt_bound = bound)
    }

    /// R8883a: pause `pause` instead of `ORDER_PAUSE` between an instruction's write tries.
    #[must_use]
    pub fn with_order_pause(self, pause: Duration) -> Self {
        self.configure(|shared| shared.order_pause = pause)
    }

    /// A7498a: wait `bound` instead of `MODE_READY_BOUND` for a Mode to take its first prompt.
    /// Call it before the first call is made.
    #[must_use]
    pub fn with_ready_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.ready_bound = bound)
    }

    /// B50(c): tell `observer` the Message ids an Agent's transcript records as another
    /// session's message, as its Signals arrive. Set once, after the Daemon opens Messages.
    pub fn observe_inbox(&self, observer: crate::InboxObserver) {
        let _ = self.shared.events.inbox.observer.set(observer);
    }

    /// A caller of the inbox may hold a lock the Rail's holder waits on, so the Rail is only
    /// tried for a bounded while; an Agent whose Machine could not be read is reached here.
    fn rail_for_inbox(&self) -> Option<std::sync::MutexGuard<'_, crate::rail::Rail>> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_millis(100);
        while std::time::Instant::now() < deadline {
            match self.shared.rail.try_lock() {
                Ok(guard) => return Some(guard),
                Err(std::sync::TryLockError::Poisoned(err)) => return Some(err.into_inner()),
                Err(std::sync::TryLockError::WouldBlock) => {
                    std::thread::yield_now();
                }
            }
        }
        None
    }

    /// MC83: the Launcher that reaches Agent `id`'s inbox, on its Machine when it has one.
    fn inbox_launcher(&self, id: &str) -> std::borrow::Cow<'_, claude_code::Launcher> {
        let machine = crate::rail::agent_id(id).ok().and_then(|node| {
            let g = self.rail_for_inbox()?;
            g.machine(node)
        });
        match machine {
            Some(machine) => std::borrow::Cow::Owned(self.launcher.on_machine(
                Some(&machine),
                Arc::clone(&self.shared.terminals),
                self.shared.rail().get_machine().ok().flatten().as_deref(),
            )),
            None => std::borrow::Cow::Borrowed(&self.launcher),
        }
    }

    /// B51, B3563c, AY9: whether Agent `id`'s Engine delivers Messages through an inbox.
    pub fn has_inbox(&self, id: &str) -> bool {
        crate::rail::agent_id(id)
            .and_then(|agent| self.shared.rail().node(agent))
            .ok()
            .and_then(|node| models::adapter(node.engine().as_deref()).ok())
            .is_none_or(models::Adapter::has_inbox)
    }

    /// B51: check Agent `id`'s Claude inbox and keep the outcome as its Rail fact `inbox`.
    pub fn inbox_check(&self, id: &str) -> contracts::agent::Inbox {
        let state = if self.awaiting_channel(id) {
            contracts::agent::Inbox::Missing
        } else {
            self.inbox_launcher(id).inbox_check(id)
        };
        self.shared.keep_inbox(id, state);
        state
    }

    /// E6, B51: a Door takes Messages once its `rup mcp` is up, or the Channel deadline passed;
    /// a note it takes before then can ask for a tool Claude Code has not connected yet.
    pub(crate) fn awaiting_channel(&self, id: &str) -> bool {
        let mcp = self
            .shared
            .rail()
            .get_mcp()
            .is_ok_and(|mcp| models::mcp_on(self.shared.mcp_env.as_deref(), mcp.on));
        if !mcp || !self.is_door(id) {
            return false;
        }
        self.shared.channel_pending(id)
    }

    /// B5763b: the receiving peer session used for durable inbox comparison.
    pub fn inbox_session(&self, id: &str) -> Option<String> {
        self.inbox_launcher(id).inbox_session(id)
    }

    /// B5763c: recover the current peer's last admitted entry when durable history is absent.
    pub fn inbox_previous(&self, id: &str) -> Result<Option<String>, contracts::agent::Inbox> {
        let path = self
            .shared
            .events
            .inbox
            .transcripts
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .get(id)
            .map(|(path, _)| path.clone());
        match path {
            Some(path) => self.inbox_launcher(id).inbox_previous(id, &path),
            None => Ok(None),
        }
    }

    /// B5763b: the exact content the current receiving permission mode will write.
    pub fn inbox_content(
        &self,
        id: &str,
        note: &claude_code::inbox::Entry,
    ) -> Result<String, contracts::agent::Inbox> {
        let launcher = self.inbox_launcher(id);
        let yolo = matches!(self.shared.runs().slot(id), Some(Slot::Running(run)) if run.yolo());
        launcher.inbox_content(id, note, yolo)
    }

    /// B50: write notes to Agent `id`'s Claude inbox; a failure is the state they stay pending under,
    /// and is the Rail fact too.
    pub fn inbox_write(
        &self,
        id: &str,
        notes: &[claude_code::inbox::Entry],
    ) -> Result<(), contracts::agent::Inbox> {
        let launcher = self.inbox_launcher(id);
        let mut runs = self.shared.runs();
        let yolo = matches!(runs.slot(id), Some(Slot::Running(run)) if run.yolo());
        let read_to = self.shared.events.inbox.read_to(id);
        crate::steer::inbox_write_lined(&launcher, &mut runs, id, notes, yolo).inspect_err(
            |state| {
                self.shared.keep_inbox(id, *state);
            },
        )?;
        let attempt = matches!(runs.slot(id), Some(Slot::Running(_)))
            .then(|| runs.slot(id).map(|slot| slot.attempt().to_string()))
            .flatten();
        drop(runs);
        // TS1: a delivered Message is the next prompt, and the vendor fires no prompt Signal for it.
        if let Some(attempt) = attempt
            && let Err(err) =
                self.shared
                    .observe(Actor::daemon(), id, &attempt, crate::Observation::Delivered)
        {
            log::warn!("agents: could not read {id}'s Message delivery as a turn start: {err}");
        }
        // Claude Code may have taken the entries up before they were in flight.
        self.shared.events.inbox.rescan(id, read_to);
        Ok(())
    }

    /// A5556: whether this Attempt has received explicit input.
    pub fn input_started(&self, id: &str) -> bool {
        matches!(self.shared.runs().slot(id), Some(Slot::Running(run)) if run.input_started())
    }

    /// Admit pending automatic Messages after explicit input, using the existing status lane.
    pub fn admit_input(&self, id: &str) {
        let mut runs = self.shared.runs();
        if let Some(Slot::Running(run)) = runs.slot_mut(id)
            && !run.input_started()
        {
            // The `submitted` seam cannot carry an error: a failed save is logged and the input
            // is not admitted, so nothing treats it as started.
            if let Err(err) = self.shared.save_input_started(id, run.attempt()) {
                log::warn!("agents: could not persist explicit inbox input for {id}: {err}");
                return;
            }
            run.start_input();
            let Some(status) = run.view().status.as_ref().cloned() else {
                return;
            };
            match run.status_event(id, status) {
                Ok(event) => self.shared.announce(Actor::daemon(), event),
                Err(err) => {
                    log::warn!("agents: could not announce {id}'s admitted input: {err}");
                }
            }
        }
    }

    /// H13: wait `bound` instead of `INTERRUPT_BOUND` for an Interrupt's title. Call it before
    /// the first call is made.
    #[must_use]
    pub fn with_interrupt_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.steer.interrupt_bound = bound)
    }

    /// B6: observe or refuse a Steer immediately before its physical Terminal write.
    /// Replace the Daemon's wiring; configure before sharing Agents.
    #[must_use]
    pub fn with_wiring(self, wiring: Arc<dyn Wiring>) -> Self {
        self.configure(|shared| shared.wiring = wiring)
    }

    /// Configure before sharing Agents; the observer runs on the Terminal input thread
    /// and must not reenter its input queue.
    #[must_use]
    pub fn with_steer_effect(
        self,
        before: impl Fn(&str) -> Result<(), RpcError> + Send + Sync + 'static,
    ) -> Self {
        self.configure(|shared| shared.steer.before_steer = Some(Arc::new(before)))
    }
}

#[cfg(test)]
pub(super) mod tests {
    use crate::agent::Runs;
    use crate::{ending, events, rail_view};
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex};
    use std::time::Duration;

    use async_trait::async_trait;
    use contracts::agent::NodeKind;
    use contracts::terminal::TitleEvent;
    use contracts::{Actor, EventData, Kind};
    use rpc::Bus;
    use serde_json::json;
    use terminal::Terminals;
    use tokio::sync::broadcast;
    use tokio::task::JoinHandle;
    use tokio::time::Instant;

    use crate::{Clock, KillsTerminals, Observation, Run, Shared, Slot, rail, watch, worktree};

    pub(crate) const PATIENCE: Duration = Duration::from_secs(60);
    /// Spelled out, not `STAR_HOLD`, so a changed hold fails these tests.
    pub(crate) const HOLD: Duration = Duration::from_millis(200);
    /// Agent `1`, watched over a stand-in for its Terminal's events, on tokio's clock, which these
    /// tests pause.
    pub(crate) struct Watched {
        pub(crate) _dir: tempfile::TempDir,
        pub(crate) shared: Arc<Shared>,
        pub(crate) terminal: broadcast::Sender<Arc<EventData>>,
        pub(crate) events: rpc::Live,
        pub(crate) watcher: JoinHandle<()>,
    }

    impl Watched {
        pub(crate) fn start() -> Self {
            let begun = Instant::now();
            let clock: Clock = Arc::new(move || begun.elapsed().as_millis() as i64);
            let adapter_clock = Arc::clone(&clock);
            let (dir, bus, shared) = shared_over_temp_dir(clock);
            let run = Run::fixture(adapter_clock, false);
            shared.runs().put("1", Slot::Running(run));
            let (terminal, terminal_events) = broadcast::channel(16);
            let events = bus.subscribe();
            let watcher = tokio::spawn(watch(
                Arc::clone(&shared),
                "1".into(),
                contracts::agent::Ordinal::parse("1").unwrap(),
                terminal_events,
            ));
            Self {
                _dir: dir,
                shared,
                terminal,
                events,
                watcher,
            }
        }

        pub(crate) fn named() -> Self {
            let watched = Self::start();
            watched.watcher.abort();
            let db = rusqlite::Connection::open(watched._dir.path().join("agents.db")).unwrap();
            db.execute(
                "INSERT INTO nodes (id,kind,name,ord) VALUES (7013,'agent','sad',0)",
                [],
            )
            .unwrap();
            let run = watched.shared.runs().forget("1").unwrap();
            watched
                .shared
                .runs()
                .insert(crate::id::AgentId::parse("7013").unwrap(), run);
            watched
        }

        /// `named()`'s Agent past `SessionStart` and mid-turn, so a prompt to it is Busy.
        pub(crate) fn working(self) -> Self {
            let payload = json!({"hook_event_name": "UserPromptSubmit"});
            self.shared
                .observe(Actor::daemon(), "7013", "1", Observation::Signal(payload))
                .unwrap();
            self
        }

        pub(crate) fn signal(&self, event: &str) {
            let payload = json!({"hook_event_name": event, "tool_name": "Bash"});
            self.shared
                .observe(Actor::daemon(), "1", "1", Observation::Signal(payload))
                .unwrap();
        }

        pub(crate) fn send(&self, data: EventData) {
            self.terminal.send(Arc::new(data)).unwrap();
        }

        pub(crate) fn star(&self) {
            self.send(EventData::TerminalTitle(TitleEvent {
                id: "1".into(),
                title: "\u{2733} Claude Code".into(),
            }));
        }

        /// The Kind of the next `agent.status`.
        pub(crate) async fn next_kind(&mut self) -> Kind {
            loop {
                let event = tokio::time::timeout(PATIENCE, self.events.recv())
                    .await
                    .expect("an agent.status in time")
                    .unwrap();
                if let EventData::AgentStatus(status) = event.data {
                    return status.status.kind;
                }
            }
        }

        /// Whether an `agent.status` is waiting.
        pub(crate) fn has_news(&mut self) -> bool {
            std::iter::from_fn(|| self.events.try_recv().ok())
                .any(|event| matches!(event.data, EventData::AgentStatus(_)))
        }
    }
    pub(crate) struct FailingKill;

    #[async_trait]
    impl KillsTerminals for FailingKill {
        async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
            Err(rpc::RpcError::internal("the kill failed"))
        }
    }

    pub(crate) struct FlakyKill(std::sync::atomic::AtomicBool);

    #[async_trait]
    impl KillsTerminals for FlakyKill {
        async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
            if self.0.swap(true, std::sync::atomic::Ordering::SeqCst) {
                Ok(())
            } else {
                Err(rpc::RpcError::internal("the kill failed"))
            }
        }
    }

    pub(crate) fn owner_agents(shared: Arc<Shared>, dir: &std::path::Path) -> crate::Agents {
        crate::Agents {
            shared,
            dir: dir.to_owned(),
            launcher: crate::Launcher::new(
                "unused",
                dir.join("claude.json"),
                dir.join("rup"),
                None,
            ),
            forked: false,
            misconfigured: false,
        }
    }

    /// A `Shared` wired to a fresh temp-dir Rail and Terminals, paired with the `Bus` it was built
    /// from so a caller can subscribe to the same events.
    pub(crate) fn shared_over_temp_dir(clock: Clock) -> (tempfile::TempDir, Bus, Arc<Shared>) {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
        let rail = rail::Rail::open(&dir.path().join("agents.db")).unwrap();
        let shared = Arc::new(Shared {
            core: crate::core::Core::start(Some(crate::core::SLOW)).unwrap(),
            github: crate::github_fold::GithubFold::default(),
            git: worktree::Git::from_env(),
            project_dir: dir.path().to_owned(),
            rail: Mutex::new(rail),
            runs: Mutex::new(HashMap::new()),
            door_lifecycle: tokio::sync::RwLock::new(()),
            bus: bus.clone(),
            ci_stops: Default::default(),
            decide: Default::default(),
            ci_commands: Default::default(),
            advice: Default::default(),
            ending: ending::State {
                kill: Arc::clone(&terminals) as Arc<dyn crate::KillsTerminals>,
                lost: Default::default(),
                continuing: Default::default(),
            },
            terminals,
            clock,
            shell: "/bin/sh".into(),
            mcp_env: None,
            channel_wait: true,
            posted: Default::default(),
            drafts: Default::default(),
            rail_view: rail_view::State::new(
                0,
                dir.path().to_owned(),
                crate::Launcher::new(
                    "claude",
                    dir.path().join("claude.json"),
                    dir.path().join("rup"),
                    None,
                ),
            ),
            me: std::sync::Weak::new(),
            resume_effect: None,
            spares: Default::default(),
            worktree_holds: Default::default(),
            signals: Default::default(),
            owned_reads: Default::default(),
            pings: Default::default(),
            ping_lane: crate::lane::Lane::new(crate::lane::PINGS),
            steer_bound: crate::STEER_BOUND,
            receipt_bound: crate::RECEIPT_BOUND,
            first_prompt_bound: crate::FIRST_PROMPT_BOUND,
            order_pause: crate::ORDER_PAUSE,
            ready_bound: crate::MODE_READY_BOUND,
            first_note_repeat: crate::FIRST_NOTE_REPEAT,
            first_note_cutoff: crate::FIRST_NOTE_CUTOFF,
            steer: crate::SteerSettings {
                before_steer: None,
                interrupt_bound: crate::INTERRUPT_BOUND,
            },
            events: events::State::new(
                crate::CHANNEL_DEADLINE,
                Arc::new(crate::stop_judge::Absent),
                Arc::new(crate::links::Absent),
            ),
            scan: crate::Scan::new(crate::SCAN_INTERVAL),
            wiring: crate::Quiet::default().shared(),
        });
        (dir, bus, shared)
    }

    /// MC83: Agents routes an Agent's inbox to its Machine, and a local Agent's to this Mac.
    #[test]
    fn mc83_agents_reaches_a_machine_agents_inbox_on_its_machine() {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let terminals = Arc::new(Terminals::open(dir.path(), bus.clone()).unwrap());
        let launcher = crate::Launcher::new(
            "claude",
            dir.path().join("claude.json"),
            dir.path().join("rup"),
            None,
        );
        let agents = crate::Agents::open_with(
            dir.path(),
            bus,
            terminals,
            launcher,
            worktree::Git::from_env(),
            crate::Quiet::default().shared(),
        )
        .unwrap();
        let db = rusqlite::Connection::open(dir.path().join("agents.db")).unwrap();
        db.execute(
            "INSERT INTO nodes (id,kind,name,ord,machine) VALUES (31,'agent','far',0,'m')",
            [],
        )
        .unwrap();
        db.execute(
            "INSERT INTO nodes (id,kind,name,ord) VALUES (32,'agent','near',1)",
            [],
        )
        .unwrap();
        assert!(matches!(
            agents.inbox_launcher("31"),
            std::borrow::Cow::Owned(_)
        ));
        assert!(matches!(
            agents.inbox_launcher("32"),
            std::borrow::Cow::Borrowed(_)
        ));
    }

    /// Fail real Rail writes immediately; SQLite lock waiting is not the behavior under test.
    pub(crate) fn refuse_rail_writes(dir: &std::path::Path) -> rusqlite::Connection {
        let db = rusqlite::Connection::open(dir.join("agents.db")).unwrap();
        db.execute_batch("CREATE TRIGGER fail_write BEFORE UPDATE ON nodes BEGIN SELECT RAISE(ABORT,'write refused'); END;").unwrap();
        db
    }

    /// `Shared` wired like `shared_over_temp_dir`, but every kill fails.
    pub(crate) fn shared_with_a_failing_kill() -> Arc<Shared> {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let rail = rail::Rail::open(&dir.path().join("agents.db")).unwrap();
        Arc::new(Shared {
            core: crate::core::Core::start(Some(crate::core::SLOW)).unwrap(),
            github: crate::github_fold::GithubFold::default(),
            git: worktree::Git::from_env(),
            project_dir: dir.path().to_owned(),
            rail: Mutex::new(rail),
            runs: Mutex::new(HashMap::new()),
            door_lifecycle: tokio::sync::RwLock::new(()),
            bus: bus.clone(),
            terminals: Arc::new(Terminals::open(dir.path(), bus).unwrap()),
            ci_stops: Default::default(),
            decide: Default::default(),
            ci_commands: Default::default(),
            advice: Default::default(),
            ending: ending::State {
                kill: Arc::new(FailingKill),
                lost: Default::default(),
                continuing: Default::default(),
            },
            clock: Arc::new(|| 0),
            shell: "/bin/sh".into(),
            mcp_env: None,
            channel_wait: true,
            posted: Default::default(),
            drafts: Default::default(),
            rail_view: rail_view::State::new(
                0,
                dir.path().to_owned(),
                crate::Launcher::new(
                    "claude",
                    dir.path().join("claude.json"),
                    dir.path().join("rup"),
                    None,
                ),
            ),
            me: std::sync::Weak::new(),
            resume_effect: None,
            spares: Default::default(),
            worktree_holds: Default::default(),
            signals: Default::default(),
            owned_reads: Default::default(),
            pings: Default::default(),
            ping_lane: crate::lane::Lane::new(crate::lane::PINGS),
            steer_bound: crate::STEER_BOUND,
            receipt_bound: crate::RECEIPT_BOUND,
            first_prompt_bound: crate::FIRST_PROMPT_BOUND,
            order_pause: crate::ORDER_PAUSE,
            ready_bound: crate::MODE_READY_BOUND,
            first_note_repeat: crate::FIRST_NOTE_REPEAT,
            first_note_cutoff: crate::FIRST_NOTE_CUTOFF,
            steer: crate::SteerSettings {
                before_steer: None,
                interrupt_bound: crate::INTERRUPT_BOUND,
            },
            events: events::State::new(
                crate::CHANNEL_DEADLINE,
                Arc::new(crate::stop_judge::Absent),
                Arc::new(crate::links::Absent),
            ),
            scan: crate::Scan::new(crate::SCAN_INTERVAL),
            wiring: crate::Quiet::default().shared(),
        })
    }

    /// A Running Agent node, with no watcher: the tests here drive `stop`/`remove` directly, so
    /// nothing reaps its Terminal's events.
    pub(crate) fn running_agent(shared: &Shared, parent: Option<&str>) -> String {
        let id = shared
            .rail()
            .insert(NodeKind::Agent, "a", parent, Some("1"))
            .unwrap()
            .base
            .id;
        shared
            .runs()
            .put(&id, Slot::Running(Run::fixture(Arc::new(|| 0), true)));
        id
    }

    pub(crate) fn with_git(shared: Arc<Shared>, git: worktree::Git) -> Arc<Shared> {
        let Ok(mut shared) = Arc::try_unwrap(shared) else {
            panic!("a second holder of Shared");
        };
        shared.git = git;
        Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        })
    }

    /// `shared`, with the stop judge's model replaced and the handle a spawned judge needs to fold
    /// its answer back in. The caller holds the only `Arc`.
    pub(crate) fn with_stop_model(
        shared: Arc<Shared>,
        model: impl crate::StopModel + 'static,
    ) -> Arc<Shared> {
        let Ok(mut shared) = Arc::try_unwrap(shared) else {
            panic!("a second holder of Shared");
        };
        shared.events.stop_model = Arc::new(model);
        Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        })
    }

    /// A plain Agent node with a Terminal, with no watcher, for a test that drives `remove` directly.
    pub(crate) fn terminal_node(shared: &Shared, parent: Option<&str>) -> String {
        shared
            .rail()
            .insert(NodeKind::Agent, "t", parent, Some("1"))
            .unwrap()
            .base
            .id
    }

    /// `Shared` wired like `shared_with_a_failing_kill`, but its kill succeeds from the second
    /// call on, so a retried `remove` can succeed.
    pub(crate) fn shared_with_a_flaky_kill() -> (tempfile::TempDir, Arc<Shared>) {
        let dir = tempfile::tempdir().unwrap();
        let bus = Bus::new();
        let rail = rail::Rail::open(&dir.path().join("agents.db")).unwrap();
        let shared = Arc::new(Shared {
            core: crate::core::Core::start(Some(crate::core::SLOW)).unwrap(),
            github: crate::github_fold::GithubFold::default(),
            git: worktree::Git::from_env(),
            project_dir: dir.path().to_owned(),
            rail: Mutex::new(rail),
            runs: Mutex::new(HashMap::new()),
            door_lifecycle: tokio::sync::RwLock::new(()),
            bus: bus.clone(),
            terminals: Arc::new(Terminals::open(dir.path(), bus).unwrap()),
            ci_stops: Default::default(),
            decide: Default::default(),
            ci_commands: Default::default(),
            advice: Default::default(),
            ending: ending::State {
                kill: Arc::new(FlakyKill(std::sync::atomic::AtomicBool::new(false))),
                lost: Default::default(),
                continuing: Default::default(),
            },
            clock: Arc::new(|| 0),
            shell: "/bin/sh".into(),
            mcp_env: None,
            channel_wait: true,
            posted: Default::default(),
            drafts: Default::default(),
            rail_view: rail_view::State::new(
                0,
                dir.path().to_owned(),
                crate::Launcher::new(
                    "claude",
                    dir.path().join("claude.json"),
                    dir.path().join("rup"),
                    None,
                ),
            ),
            me: std::sync::Weak::new(),
            resume_effect: None,
            spares: Default::default(),
            worktree_holds: Default::default(),
            signals: Default::default(),
            owned_reads: Default::default(),
            pings: Default::default(),
            ping_lane: crate::lane::Lane::new(crate::lane::PINGS),
            steer_bound: crate::STEER_BOUND,
            receipt_bound: crate::RECEIPT_BOUND,
            first_prompt_bound: crate::FIRST_PROMPT_BOUND,
            order_pause: crate::ORDER_PAUSE,
            ready_bound: crate::MODE_READY_BOUND,
            first_note_repeat: crate::FIRST_NOTE_REPEAT,
            first_note_cutoff: crate::FIRST_NOTE_CUTOFF,
            steer: crate::SteerSettings {
                before_steer: None,
                interrupt_bound: crate::INTERRUPT_BOUND,
            },
            events: events::State::new(
                crate::CHANNEL_DEADLINE,
                Arc::new(crate::stop_judge::Absent),
                Arc::new(crate::links::Absent),
            ),
            scan: crate::Scan::new(crate::SCAN_INTERVAL),
            wiring: crate::Quiet::default().shared(),
        });
        (dir, shared)
    }
}
