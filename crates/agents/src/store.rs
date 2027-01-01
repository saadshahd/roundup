use super::*;
use crate::core::here;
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
        rail.hand_off_pending()?;
        crate::changes_fill::fill_earlier(&rail, &git, project)
            .map_err(|error| OpenError::from(format!("fill earlier changes: {error}")))?;
        crate::limits::global().keep_in(&db, crate::limits::unix_now());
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
        let rail_reader = rail::Rail::open_reader(&db)?;
        let runs = crate::kept_runs::kept_runs(&rail)?;
        let core = crate::core::Core::start(cfg!(test).then_some(crate::core::SLOW))
            .map_err(|error| OpenError::from(format!("start the core thread: {error}")))?;
        let agents = Self {
            shared: Arc::new_cyclic(|me| Shared {
                core,
                github: crate::github_fold::GithubFold::default(),
                git,
                project_dir: project.to_owned(),
                rail: Mutex::new(rail),
                runs: Mutex::new(runs),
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
                    terminals_known: Default::default(),
                    launch_stops: Default::default(),
                },
                terminals,
                clock: Arc::new(|| now_ms().max(0)),
                shell: std::env::var_os("SHELL")
                    .map(|shell| shell.to_string_lossy().into_owned())
                    .filter(|shell| !shell.is_empty())
                    .unwrap_or_else(|| "/bin/sh".into()),
                mcp_env: std::env::var_os("ROUNDUP_MCP"),
                channel_wait: std::env::var_os("ROUNDUP_CHANNEL_WAIT").is_none_or(|v| v != "off"),
                drafts: Default::default(),
                rail_view: rail_view::State::new(
                    now_ms().max(0),
                    dir.to_owned(),
                    launcher.clone(),
                    rail_reader,
                ),
                me: me.clone(),
                resume_effect: None,
                spares: Default::default(),
                worktree_holds: Default::default(),
                signals: Default::default(),
                owned_reads: Default::default(),
                steer_bound: events::bound_from_env("ROUNDUP_STEER_BOUND_MS", STEER_BOUND),
                receipt_bound: events::bound_from_env("ROUNDUP_RECEIPT_BOUND_MS", RECEIPT_BOUND),
                resume_ack_cap: None,
                first_prompt_bound: events::bound_from_env(
                    "ROUNDUP_FIRST_PROMPT_BOUND_MS",
                    crate::FIRST_PROMPT_BOUND,
                ),
                order_pause: crate::ORDER_PAUSE,
                ready_bound: crate::MODE_READY_BOUND,
                note_repeat: crate::first_prompt::NoteRepeat::from_env(),
                steer: crate::SteerSettings {
                    before_steer: None,
                    interrupt_bound: interrupt_bound_from_env(),
                    read_delay: Duration::ZERO,
                },
                events: events::State::new(
                    channel_deadline_from_env(),
                    Arc::new(launcher.stop_judge()),
                ),
                scan: Scan::new(scan_interval_from_env()),
                wiring,
            }),
            dir: dir.to_owned(),
            launcher,
            forked,
            misconfigured: false,
            choose_gate: Default::default(),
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
        let clock: Clock = Arc::new(clock);
        self.shared.rail_view.sleeps.set_awake(Arc::clone(&clock));
        self.configure(|shared| {
            shared.clock = clock;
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

    /// B51, B3563c, AY9: whether Agent `id`'s Engine delivers Messages through an inbox.
    pub async fn has_inbox(&self, id: &str) -> bool {
        let Ok(agent) = crate::rail::agent_id(id) else {
            return true;
        };
        self.shared
            .on_state(here!(), move |state| {
                state
                    .rail()
                    .node(agent)
                    .ok()
                    .and_then(|node| models::adapter(node.engine().as_deref()).ok())
                    .is_none_or(models::Adapter::has_inbox)
            })
            .await
    }

    /// B51: check Agent `id`'s Claude inbox and keep the outcome as its Rail fact `inbox`.
    pub async fn inbox_check(&self, id: &str) -> contracts::agent::Inbox {
        let key = id.to_owned();
        let awaiting = self
            .shared
            .on_state(here!(), move |state| state.shared().awaiting_channel(&key))
            .await;
        let state = if awaiting {
            contracts::agent::Inbox::Missing
        } else {
            self.inbox_launcher_on_core(id).await.inbox_check(id)
        };
        self.shared.keep_inbox(id, state);
        state
    }

    /// B5763b: the receiving peer session used for durable inbox comparison.
    pub async fn inbox_session(&self, id: &str) -> Option<String> {
        self.inbox_launcher_on_core(id).await.inbox_session(id)
    }

    /// B5763c: recover the current peer's last admitted entry when durable history is absent.
    pub async fn inbox_previous(
        &self,
        id: &str,
    ) -> Result<Option<String>, contracts::agent::Inbox> {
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
            Some(path) => self
                .inbox_launcher_on_core(id)
                .await
                .inbox_previous(id, &path),
            None => Ok(None),
        }
    }

    /// B5763b: renders the exact content the current receiving permission mode will write.
    pub async fn inbox_renderer(
        &self,
        id: &str,
    ) -> Box<
        dyn Fn(&claude_code::inbox::Entry) -> Result<String, contracts::agent::Inbox> + Send + Sync,
    > {
        let launcher = self.inbox_launcher_on_core(id).await.into_owned();
        let key = id.to_owned();
        let yolo = self
            .shared
            .on_state(here!(), move |state| {
                matches!(state.runs().slot(&key), Some(Slot::Running(run)) if run.yolo())
            })
            .await;
        let id = id.to_owned();
        Box::new(move |note| launcher.inbox_content(&id, note, yolo))
    }

    /// B50: write notes to Agent `id`'s Claude inbox; a failure is the state they stay pending under,
    /// and is the Rail fact too.
    pub async fn inbox_write(
        &self,
        id: &str,
        notes: &[claude_code::inbox::Entry],
    ) -> Result<(), contracts::agent::Inbox> {
        let launcher = self.inbox_launcher_on_core(id).await.into_owned();
        let key = id.to_owned();
        let notes = notes.to_vec();
        let read_to = self.shared.events.inbox.read_to(id);
        self.shared
            .on_state(here!(), move |state| {
                let id = key.as_str();
                let (shared, mut runs) = (state.shared(), state.runs());
                if runs.slot(id).is_some_and(Slot::closing) {
                    return Err(contracts::agent::Inbox::Missing);
                }
                let yolo = matches!(runs.slot(id), Some(Slot::Running(run)) if run.yolo());
                let written =
                    crate::steer::inbox_write_lined(&launcher, &mut runs, id, &notes, yolo)
                        .inspect_err(|inbox| {
                            shared.keep_inbox(id, *inbox);
                        })?;
                shared.record_first_note(runs.slot_mut(id), written, &launcher);
                let attempt = matches!(runs.slot(id), Some(Slot::Running(_)))
                    .then(|| runs.slot(id).map(|slot| slot.attempt().to_string()))
                    .flatten();
                drop(runs);
                // TS1: a delivered Message is the next prompt, and the vendor fires no prompt Signal for it.
                if let Some(attempt) = attempt
                    && let Err(err) =
                        shared.observe(Actor::daemon(), id, &attempt, crate::Observation::Delivered)
                {
                    log::warn!(
                        "agents: could not read {id}'s Message delivery as a turn start: {err}"
                    );
                }
                Ok(())
            })
            .await?;
        // Claude Code may have taken the entries up before they were in flight.
        self.shared.events.inbox.rescan(id, read_to);
        Ok(())
    }

    /// A5556: whether this Attempt has received explicit input.
    pub async fn input_started(&self, id: &str) -> bool {
        let key = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                matches!(state.runs().slot(&key), Some(Slot::Running(run)) if run.input_started())
            })
            .await
    }

    /// Admit pending automatic Messages after explicit input, using the existing status lane.
    pub async fn admit_input(&self, id: &str) {
        let key = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                let id = key.as_str();
                let (shared, mut runs) = (state.shared(), state.runs());
                if let Some(Slot::Running(run)) = runs.slot_mut(id)
                    && !run.input_started()
                {
                    // The `submitted` seam cannot carry an error: a failed save is logged and the input
                    // is not admitted, so nothing treats it as started.
                    if let Err(err) = shared.save_input_started(id, run.attempt()) {
                        log::warn!(
                            "agents: could not persist explicit inbox input for {id}: {err}"
                        );
                        return;
                    }
                    run.start_input();
                    let Some(status) = run.view().status.as_ref().cloned() else {
                        return;
                    };
                    match run.status_event(id, status) {
                        Ok(event) => shared.announce(Actor::daemon(), event),
                        Err(err) => {
                            log::warn!("agents: could not announce {id}'s admitted input: {err}");
                        }
                    }
                }
            })
            .await;
    }

    /// H13: wait `bound` instead of `INTERRUPT_BOUND` for an Interrupt's title. Call it before
    /// the first call is made.
    #[must_use]
    pub fn with_interrupt_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.steer.interrupt_bound = bound)
    }

    #[must_use]
    pub fn with_read_delay(self, delay: Duration) -> Self {
        self.configure(|shared| shared.steer.read_delay = delay)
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
pub(super) mod tests;
