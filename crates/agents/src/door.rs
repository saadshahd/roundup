use super::*;

impl Shared {
    /// F5: scan Door `id`, whose program's arguments hold `marker`, from the next tick on.
    pub(super) fn scan_door(self: &Arc<Self>, id: &str, marker: String) -> Result<(), RpcError> {
        self.scan
            .doors
            .lock()
            .map_err(|_| RpcError::internal("scan doors lock is poisoned"))?
            .insert(id.to_owned(), marker);
        if self.scan.started.swap(true, Ordering::SeqCst) {
            return Ok(());
        }
        let (me, interval) = (self.me.clone(), self.scan.interval);
        let observed = Arc::clone(&self.events.observed);
        tokio::spawn(async move {
            let mut settling = false;
            loop {
                let woken = observed.notified();
                tokio::pin!(woken);
                woken.as_mut().enable();
                let Some(shared) = me.upgrade() else { break };
                let wanted = shared.scan_wanted();
                drop(shared);
                if !wanted && !settling {
                    woken.await;
                    continue;
                }
                settling = wanted;
                tokio::time::sleep(interval).await;
                let Some(shared) = me.upgrade() else { break };
                shared.scan_once().await;
            }
        });
        Ok(())
    }

    fn scan_wanted(&self) -> bool {
        let runs = self.runs();
        let Ok(doors) = self.scan.doors.lock() else {
            return false;
        };
        let may_start = |id: &String| match runs.slot(id) {
            Some(Slot::Running(run)) if !run.ended() && !run.closing() => {
                !run.view().status.as_ref().is_some_and(|status| {
                    matches!(status.kind, Kind::Idle | Kind::NeedsYou | Kind::Done)
                })
            }
            _ => false,
        };
        doors.keys().any(may_start) || runs.iter().any(|(_, agent)| !agent.facts.strays.is_empty())
    }

    /// F5: read the process table once if a Door runs, and announce each Door whose strays changed.
    pub(super) async fn scan_once(&self) {
        let live: Vec<(String, String)> = {
            let runs = self.runs();
            let Ok(mut doors) = self.scan.doors.lock() else {
                return log::warn!("agents: the scan doors lock is poisoned");
            };
            doors.retain(|id, _| {
                matches!(runs.slot(id), Some(Slot::Running(run)) if !run.ended() && !run.closing())
            });
            doors
                .iter()
                .map(|(id, marker)| (id.clone(), marker.clone()))
                .collect()
        };
        let snapshot = if live.is_empty() {
            String::new()
        } else {
            match self
                .ps_rows(ps_table::MAX_AGE)
                .await
                .map(|snapshot| snapshot.with_comm())
            {
                Ok(table) => table,
                Err(err) => return log::warn!("agents: cannot read the process table: {err}"),
            }
        };
        let mut table = scan::parse(&snapshot);
        let programs = claude_code::programs();
        let listed = self.terminals.list().await;
        let mut now: HashMap<String, Vec<Stray>> = live
            .iter()
            .map(|(id, marker)| {
                let owned: Vec<u32> = listed
                    .iter()
                    .filter(|info| info.owner.as_deref() == Some(id.as_str()))
                    .filter_map(|info| self.terminals.program_pid(&info.id))
                    .collect();
                (
                    id.clone(),
                    scan::strays(&mut table, marker, &owned, programs),
                )
            })
            .collect();
        let changed: Vec<(String, Vec<Stray>)> = {
            let mut runs = self.runs();
            let mut changed = Vec::new();
            for (id, agent) in runs.iter_mut() {
                let stray = now.remove(&id.to_string()).unwrap_or_default();
                if agent.facts.strays != stray {
                    agent.facts.strays = stray.clone();
                    changed.push((id.to_string(), stray));
                }
            }
            changed
        };
        for (id, stray) in changed {
            self.bus.emit(
                Actor::daemon(),
                EventData::AgentStray(StrayEvent { id, stray }),
            );
        }
    }
}

impl Agents {
    /// A4452c: type the reserved user text only into the matching fresh, idle Mode Agent.
    /// The coordinator persists its Typing fence before calling; never retry this effect.
    pub async fn mode_prompt(&self, id: &str, attempt: &str, text: &str) -> Result<(), RpcError> {
        // A7498a: only this wait ends as a known failure; nothing is typed until it is over.
        let signalless = self.signalless(id);
        let ready = async {
            loop {
                let observed = self.shared.events.observed.notified();
                {
                    let runs = self.shared.runs();
                    match runs.slot(id) {
                        Some(Slot::Running(run))
                            if run.attempt() == attempt && !run.ended() && !run.closing() =>
                        {
                            if (run.session_started().is_some() || signalless)
                                && !run.first().pending()
                                && run
                                    .view()
                                    .status
                                    .as_ref()
                                    .is_some_and(|s| s.kind == contracts::Kind::Idle)
                            {
                                return Ok(());
                            }
                        }
                        _ => {
                            return Err(RpcError::conflict(
                                "fresh Mode Agent Attempt is no longer live",
                            ));
                        }
                    }
                }
                observed.await;
            }
        };
        tokio::time::timeout(self.shared.ready_bound, ready)
            .await
            .map_err(|_| {
                RpcError::not_accepted("Mode Agent did not become ready; nothing was typed")
            })??;
        let name = self.shared.rail().name_or_gone(id)?;
        self.shared
            .prompt(
                id,
                text,
                Some(attempt),
                true,
                false,
                Some(PromptRecord {
                    attempt: None,
                    revision: None,
                    written: None,
                    retry_enter: true,
                }),
            )
            .await
            .map_err(|error| {
                RpcError::unknown_outcome(format!(
                    "Mode {name} ({id}): the prompt was typed and no receipt came: {}; \
                     check it before starting it again",
                    PromptError::from(error)
                ))
            })
    }

    fn signalless(&self, id: &str) -> bool {
        let engine = self.shared.node(id).ok().and_then(|node| node.engine());
        matches!(
            crate::models::adapter(engine.as_deref()),
            Ok(crate::models::Adapter::Codex)
        )
    }

    pub fn mode_start_bound(&self, id: &str, engine: Option<&str>) -> std::time::Duration {
        let named = engine.map(|engine| {
            matches!(
                crate::models::adapter(Some(engine)),
                Ok(crate::models::Adapter::Codex)
            )
        });
        if named.unwrap_or_else(|| self.signalless(id)) {
            std::time::Duration::from_secs(15)
        } else {
            crate::events::bound_from_env(
                "ROUNDUP_FIRST_PROMPT_BOUND_MS",
                crate::FIRST_PROMPT_BOUND,
            )
        }
    }

    /// Stop the program before a fresh Mode Agent run.
    pub async fn stop_before_restart(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.shared.stop(actor, id).await
    }

    /// A4452c: start a fresh Mode Agent run and await SessionStart within `bound`.
    /// A4665: a failed start is retryable only after no launched program remains;
    /// unconfirmed cleanup returns UNKNOWN_OUTCOME to keep the coordinator's fence.
    pub async fn restart_mode(
        &self,
        ctx: &Ctx,
        params: &contracts::agent::ModeRestartParams,
        bound: Duration,
    ) -> Result<RailNode, RpcError> {
        let id = params.id.as_str();
        let parked = self.shared.node(id)?;
        // A7494c: a nested Mode restarts as a root Mode does.
        let under_root = parked.parent.as_deref().is_none_or(|parent| {
            self.shared
                .node(parent)
                .is_ok_and(|node| node.kind() == NodeKind::Agent && node.parent.is_none())
        });
        if parked.kind() != NodeKind::Agent
            || !under_root
            || parked
                .mode_prompt()
                .as_deref()
                .is_none_or(|prompt| prompt.trim().is_empty())
        {
            return Err(RpcError::conflict(
                "only a Mode Agent at the root or under its root starter can be restarted",
            ));
        }
        let params = StartDoorParams {
            prompt: None,
            id: id.to_owned(),
            model: parked.model().or(params.model.clone()),
            effort: parked.effort(),
            permission_mode: params
                .permission_mode
                .or_else(|| self.launcher.selected_permission_mode(id)),
            // U3802: the Engine the call names; a start naming none keeps the one the Mode
            // parked, in `start_with_role`.
            engine: params.engine.clone(),
            cols: None,
            rows: None,
        };
        // A failed launch can have crossed the program boundary before its Rail attachment
        // failed. Only an authoritative Terminal snapshot can rule out that orphan.
        let before = self.shared.terminals.list().await;
        let node = match self
            .start_with_role(
                ctx,
                params,
                Some(String::new()),
                true,
                Role::Agent,
                NodeKind::Agent,
            )
            .await
        {
            Ok(node) => node,
            Err(error) => {
                if self.shared.terminals.list().await.iter().any(|terminal| {
                    terminal.running && !before.iter().any(|old| old.id == terminal.id)
                }) {
                    return Err(RpcError::unknown_outcome(format!(
                        "{error}; fresh Mode Agent cleanup is not confirmed"
                    )));
                }
                return Err(error);
            }
        };
        let attempt = node
            .attempt()
            .map(|attempt| attempt.to_string())
            .unwrap_or_default();
        let signalless = self.signalless(id);
        let started = async {
            loop {
                let observed = self.shared.events.observed.notified();
                let seen = matches!(
                    self.shared.runs().slot(id),
                    Some(Slot::Running(run)) if run.attempt() == attempt
                        && (run.session_started().is_some() || (signalless && run.shows_idle_prompt()))
                );
                if seen {
                    return;
                }
                observed.await;
            }
        };
        if tokio::time::timeout(bound, started).await.is_err() {
            let cause = format!(
                "{id}: Mode Agent did not start a session within {}s",
                bound.as_secs()
            );
            let stopped = self.shared.stop(ctx.actor.clone(), id).await;
            let cleanup = match stopped {
                Ok(()) => match node.terminal_id() {
                    Some(terminal) => self.shared.confirm_terminal_exit(&terminal).await,
                    None => Err(RpcError::unknown_outcome(
                        "fresh Mode Agent Terminal is unknown",
                    )),
                },
                Err(error) => Err(error),
            };
            if let Err(error) = cleanup {
                return Err(RpcError::unknown_outcome(format!("{cause}; {error}")));
            }
            return Err(RpcError::conflict(cause));
        }
        self.shared.node(id).map_err(|error| {
            RpcError::unknown_outcome(format!(
                "fresh Mode Agent started but could not be read: {error}"
            ))
        })
    }

    /// A7: start a Workstream's Door. A23: a Door with A21 data resumes that conversation exactly as
    /// `resume` does (so a saved conversation that cannot resume fails and never starts fresh);
    /// any other Door, its first start included, starts fresh.
    pub(super) async fn start_door(
        &self,
        ctx: &Ctx,
        mut params: StartDoorParams,
    ) -> Result<RailNode, RpcError> {
        if params.prompt.is_some() && ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not supply a Door first prompt",
            ));
        }
        let first = params.prompt.take();
        self.start_with_role(ctx, params, first, true, Role::Door, NodeKind::Workstream)
            .await
    }

    /// `first` requests a fresh conversation, replacing the saved order as its first prompt.
    pub(super) async fn start_with_role(
        &self,
        ctx: &Ctx,
        StartDoorParams {
            prompt: _,
            id,
            model,
            effort,
            permission_mode,
            engine,
            cols,
            rows,
        }: StartDoorParams,
        first: Option<String>,
        startup_context: bool,
        role: Role,
        kind: NodeKind,
    ) -> Result<RailNode, RpcError> {
        let size = self.terminal_size(cols, rows)?;
        models::check_engine(engine.as_deref())?;
        self.check_on(engine.as_deref())?;
        models::check_permissions(&ctx.actor, permission_mode)?;
        let _lifecycle = self.shared.door_lifecycle.read().await;
        let id = id.as_str();
        let saved = {
            let rail = self.shared.rail();
            if rail.node(crate::rail::agent_id(id)?)?.kind() != kind {
                return Err(RpcError::conflict(format!(
                    "{id} has the wrong Rail kind for this start"
                )));
            }
            rail.has_conversation(crate::rail::agent_id(id)?)?
        };
        let own = model.is_some() || effort.is_some();
        // A5214b: a Mode Agent starts on the Model its Mode parked.
        let named_engine = engine;
        let parked = self.shared.rail().node(crate::rail::agent_id(id)?)?;
        // U3802: a fresh start runs the Engine the call names, else the one the node parked;
        // a saved conversation resumes on the Engine it parked, a call naming another refused
        // below.
        let engine = if saved && first.is_none() {
            parked.engine()
        } else {
            named_engine.clone().or_else(|| parked.engine())
        };
        let (model, effort) = if !saved && !own {
            (parked.model(), parked.effort())
        } else {
            (model, effort)
        };
        let pair = self.choose(role, engine, model, effort)?;
        if saved && first.is_none() {
            // A36: a resume takes the pair the Door parked; one the call names replaces it.
            if own {
                let current = models::current();
                let parked_engine = parked.engine();
                let parked_engine = parked_engine.as_deref().unwrap_or(&current);
                // U3802: a saved conversation is its Engine's; a resume naming another Engine is
                // refused rather than restarted on a fresh one.
                if let Some(named) = named_engine.as_deref()
                    && named != parked_engine
                {
                    return Err(RpcError::conflict(format!(
                        "{id} parked a {parked_engine} conversation: restart it on its own engine or reopen it"
                    )));
                }
                self.shared.rail().set_pair(
                    crate::rail::agent_id(id)?,
                    named_engine.as_deref().or(Some(parked_engine)),
                    pair.model.as_deref().or(parked.model().as_deref()),
                    pair.effort.as_deref().or(parked.effort().as_deref()),
                    pair.route_reason.as_deref(),
                )?;
            }
            return self
                .resume_saved(ctx, id, START_DOOR_ACK_BOUND, permission_mode, size)
                .await;
        }
        // LP8753a: a program the core lists live for this node is its run; none starts beside it.
        if self.attach_live(id).await {
            ctx.emit(EventData::RailChanged);
            return self.shared.node(id);
        }
        let listed = self.shared.terminals.list().await;
        let attempt = {
            let mut rail = self.shared.rail();
            let node = rail.node(crate::rail::agent_id(id)?)?;
            if node.kind() != kind {
                return Err(RpcError::conflict(format!(
                    "{id} has the wrong Rail kind for this start"
                )));
            }
            let mut runs = self.shared.runs();
            if let Some(slot) = runs.slot(id) {
                let live = match slot {
                    Slot::Running(run) => {
                        run.closing()
                            || listed
                                .iter()
                                .any(|t| t.id == run.terminal_id() && t.running)
                    }
                    _ => true,
                };
                if live {
                    let owner = if role == Role::Door { "Door" } else { "Agent" };
                    return Err(RpcError::conflict(format!(
                        "{owner} {id} is already active"
                    )));
                }
            }
            rail.set_pair(
                crate::rail::agent_id(id)?,
                Some(pair.engine.as_str()),
                pair.model.as_deref(),
                pair.effort.as_deref(),
                pair.route_reason.as_deref(),
            )?;
            let attempt = rail.allocate_attempt(crate::rail::agent_id(id)?)?;
            self.shared.wiring.note_start(&pair.engine, self.now())?;
            self.shared.events.observed.notify_waiters();
            runs.put(
                id,
                Slot::Starting {
                    attempt: attempt.clone(),
                    since: (self.shared.clock)(),
                    named: false,
                    branch: None,
                    parked: VecDeque::new(),
                },
            );
            attempt
        };
        // U6000e: the starting row is published before the launch steps.
        ctx.emit(EventData::RailChanged);
        let project = self.project_dir().to_owned();
        if let Err(err) = self
            .run_agent(
                Launch {
                    id,
                    attempt: &attempt,
                    cwd: &project,
                    origin: Origin::Fresh,
                    attach: Attach::Now,
                    permission: permission_mode.into(),
                    size,
                    branch: None,
                    base: None,
                    prompt: None,
                },
                first,
                startup_context,
            )
            .await
        {
            let mut rail = self.shared.rail();
            let mut runs = self.shared.runs();
            if runs.slot(id).is_some_and(|slot| slot.attempt() == attempt) {
                runs.forget(id);
                rail.detach_terminal(crate::rail::agent_id(id)?)?;
            }
            drop((rail, runs));
            ctx.emit(EventData::RailChanged);
            return Err(err);
        }
        ctx.emit(EventData::RailChanged);
        self.shared.node(id)
    }
}

/// F5: what the scan of the Doors' process trees keeps.
pub(super) struct Scan {
    /// How long between two reads of the process table.
    pub(super) interval: Duration,
    /// The scan loop starts with the first Door and ends with the Daemon.
    pub(super) started: AtomicBool,
    /// Each started Door's marker: the path its program's arguments hold.
    pub(super) doors: Mutex<HashMap<String, String>>,
    /// DS9740a: the one snapshot every reader of the process table shares.
    pub(super) table: ps_table::PsTable,
}

impl Scan {
    pub(super) fn new(interval: Duration) -> Self {
        Self {
            interval,
            started: AtomicBool::new(false),
            doors: Mutex::new(HashMap::new()),
            table: ps_table::PsTable::default(),
        }
    }
}

/// F5: `ROUNDUP_SCAN_MS` when it is a positive whole number of milliseconds, else `SCAN_INTERVAL`.
pub(super) fn scan_interval_from_env() -> Duration {
    match std::env::var("ROUNDUP_SCAN_MS") {
        Ok(ms) => match ms.parse::<u64>() {
            Ok(ms) if ms > 0 => Duration::from_millis(ms),
            _ => {
                log::warn!("agents: ROUNDUP_SCAN_MS={ms:?} is not positive milliseconds; ignored");
                SCAN_INTERVAL
            }
        },
        Err(_) => SCAN_INTERVAL,
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::*;
    use crate::store::tests::Watched;

    fn ps_calls() -> u64 {
        rpc::busy::snapshot()
            .into_iter()
            .filter(|row| row.kind == contracts::BusyKind::Spawn && row.name == "ps")
            .map(|row| row.calls)
            .sum()
    }

    #[tokio::test(start_paused = true)]
    async fn dl11566d_idle_agents_start_no_ps_in_60_s() {
        let watched = Watched::named();
        let _ = watched.watcher.await;
        let mut shared = Arc::into_inner(watched.shared).unwrap();
        let shared = Arc::new_cyclic(|me| {
            shared.me = me.clone();
            shared
        });
        let signal = |event: &str| {
            let payload = serde_json::json!({ "hook_event_name": event });
            shared
                .observe(Actor::daemon(), "7013", "1", Observation::Signal(payload))
                .unwrap();
        };
        signal("Stop");
        shared.scan_door("7013", "marker".into()).unwrap();
        let minute = Duration::from_secs(60);
        tokio::time::sleep(minute).await;
        assert_eq!(ps_calls(), 0, "the Door waits for its next prompt");

        signal("UserPromptSubmit");
        tokio::time::sleep(5 * crate::SCAN_INTERVAL).await;
        assert!(ps_calls() >= 2, "a turn may start a program");

        signal("Stop");
        tokio::time::sleep(3 * crate::SCAN_INTERVAL).await;
        let settled = ps_calls();
        tokio::time::sleep(minute).await;
        assert_eq!(ps_calls(), settled, "the scan ends after the turn");
    }
}
