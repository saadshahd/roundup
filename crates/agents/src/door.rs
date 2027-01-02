use super::*;
use crate::core::here;

impl Shared {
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
                let wanted = shared
                    .on_state(here!(), |state| state.shared().scan_wanted())
                    .await;
                drop(shared);
                if !wanted && !settling {
                    woken.await;
                    continue;
                }
                tokio::time::sleep(interval).await;
                let Some(shared) = me.upgrade() else { break };
                settling = shared
                    .on_state(here!(), |state| state.shared().scan_wanted())
                    .await;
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

    pub(super) async fn scan_once(self: &Arc<Self>) {
        let live = self
            .on_state(here!(), |state| {
                let runs = state.runs();
                let Ok(mut doors) = state.shared().scan.doors.lock() else {
                    log::warn!("agents: the scan doors lock is poisoned");
                    return None;
                };
                doors.retain(|id, _| {
                    matches!(runs.slot(id), Some(Slot::Running(run)) if !run.ended() && !run.closing())
                });
                let live: Vec<(String, String)> = doors
                    .iter()
                    .map(|(id, marker)| (id.clone(), marker.clone()))
                    .collect();
                Some(live)
            })
            .await;
        let Some(live) = live else { return };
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
        let changed: Vec<(String, Vec<Stray>)> = self
            .on_state(here!(), move |state| {
                let mut runs = state.runs();
                let empty: &[Stray] = &[];
                let any_diff = runs.iter().any(|(id, agent)| {
                    agent.facts.strays.as_slice()
                        != now.get(&id.to_string()).map_or(empty, Vec::as_slice)
                });
                let mut changed = Vec::new();
                if any_diff {
                    for (id, agent) in runs.iter_mut() {
                        let stray = now.remove(&id.to_string()).unwrap_or_default();
                        if agent.facts.strays != stray {
                            agent.facts.strays = stray.clone();
                            changed.push((id.to_string(), stray));
                        }
                    }
                }
                changed
            })
            .await;
        for (id, stray) in changed {
            self.bus.emit(
                Actor::daemon(),
                EventData::AgentStray(StrayEvent { id, stray }),
            );
        }
    }
}

pub(super) enum First {
    Saved,
    Fresh,
    Prompt(String),
    Reserved(String),
}

impl Agents {
    pub async fn mode_prompt(&self, id: &str, attempt: &str, text: &str) -> Result<(), RpcError> {
        if self.adapter_of(id).await?.delivers_prompt() {
            return Ok(());
        }
        let ready = async {
            loop {
                let observed = self.shared.events.observed.notified();
                let (watched, expected) = (id.to_owned(), attempt.to_owned());
                let verdict = self
                    .shared
                    .on_state(here!(), move |state| -> Result<bool, RpcError> {
                        let runs = state.runs();
                        match runs.slot(&watched) {
                            Some(Slot::Running(run))
                                if run.attempt() == expected && !run.ended() && !run.closing() =>
                            {
                                Ok(run.session_started().is_some()
                                    && !run.first().pending()
                                    && run
                                        .view()
                                        .status
                                        .as_ref()
                                        .is_some_and(|s| s.kind == contracts::Kind::Idle))
                            }
                            _ => Err(RpcError::conflict(
                                "fresh Mode Agent Attempt is no longer live",
                            )),
                        }
                    })
                    .await;
                if verdict? {
                    return Ok::<(), RpcError>(());
                }
                observed.await;
            }
        };
        tokio::time::timeout(self.shared.ready_bound, ready)
            .await
            .map_err(|_| {
                RpcError::not_accepted("Mode Agent did not become ready; nothing was typed")
            })??;
        let named = id.to_owned();
        let name = self
            .shared
            .on_state(here!(), move |state| state.rail().name_or_gone(&named))
            .await?;
        self.shared
            .clone()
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

    pub fn mode_start_bound(&self) -> Duration {
        self.shared.first_prompt_bound
    }

    pub async fn stop_before_restart(
        &self,
        actor: Actor,
        id: &str,
        engine: Option<&str>,
    ) -> Result<(), RpcError> {
        models::check_engine(engine)?;
        self.check_on(engine)?;
        self.check_installed(engine)?;
        self.shared.stop(actor, id).await
    }

    pub async fn restart_mode(
        &self,
        ctx: &Ctx,
        params: &contracts::agent::ModeRestartParams,
        prompt: &str,
        bound: Duration,
    ) -> Result<RailNode, RpcError> {
        let id = params.id.as_str();
        let parked = self.shared.node_on_core(id).await?;
        let under_root = match parked.parent.as_deref() {
            None => true,
            Some(parent) => self
                .shared
                .node_on_core(parent)
                .await
                .is_ok_and(|node| node.kind() == NodeKind::Agent && node.parent.is_none()),
        };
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
        let same = params.engine.is_none() || params.engine == parked.engine();
        let params = StartDoorParams {
            prompt: None,
            id: id.to_owned(),
            model: parked.model().filter(|_| same).or(params.model.clone()),
            effort: parked.effort().filter(|_| same),
            permission_mode: params
                .permission_mode
                .or_else(|| self.launcher.selected_permission_mode(id)),
            engine: params.engine.clone(),
            cols: None,
            rows: None,
        };
        let before = self.shared.terminals.list().await;
        let node = match self
            .start_with_role(
                ctx,
                params,
                First::Reserved(prompt.to_owned()),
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
        let carried = self
            .adapter_of(id)
            .await
            .is_ok_and(models::Adapter::delivers_prompt);
        let started = self.launch_answered(id, &attempt, carried);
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
        self.shared.node_on_core(id).await.map_err(|error| {
            RpcError::unknown_outcome(format!(
                "fresh Mode Agent started but could not be read: {error}"
            ))
        })
    }

    async fn launch_answered(&self, id: &str, attempt: &str, carried: bool) {
        loop {
            let observed = self.shared.events.observed.notified();
            let (watched, expected) = (id.to_owned(), attempt.to_owned());
            let seen = self
                .shared
                .on_state(here!(), move |state| {
                    matches!(
                        state.runs().slot(&watched),
                        Some(Slot::Running(run)) if run.attempt() == expected
                            && if carried { run.answers_launch() } else { run.session_started().is_some() }
                    )
                })
                .await;
            if seen {
                return;
            }
            observed.await;
        }
    }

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
        let first = params.prompt.take().map_or(First::Saved, First::Prompt);
        self.start_with_role(ctx, params, first, true, Role::Door, NodeKind::Workstream)
            .await
    }

    pub(super) async fn start_door_fresh(
        &self,
        ctx: &Ctx,
        params: StartDoorParams,
        prompt: Option<String>,
    ) -> Result<RailNode, RpcError> {
        self.start_with_role(
            ctx,
            params,
            prompt.map_or(First::Fresh, First::Prompt),
            true,
            Role::Door,
            NodeKind::Workstream,
        )
        .await
    }

    #[async_recursion::async_recursion]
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
        first: First,
        startup_context: bool,
        role: Role,
        kind: NodeKind,
    ) -> Result<RailNode, RpcError> {
        let size = self.terminal_size(cols, rows)?;
        let engine = models::named(engine);
        models::check_engine(engine.as_deref())?;
        self.check_on(engine.as_deref())?;
        models::check_permissions(&ctx.actor, permission_mode)?;
        let lifecycle = self.shared.door_lifecycle.read().await;
        let id = id.as_str();
        let agent = crate::rail::agent_id(id)?;
        let wire = id.to_owned();
        let (saved, parked, kept) = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let rail = state.rail();
                let parked = rail.node(agent)?;
                if parked.kind() != kind {
                    return Err(RpcError::conflict(format!(
                        "{wire} has the wrong Rail kind for this start"
                    )));
                }
                let kept = match kind {
                    NodeKind::Workstream => rail.spawn_prompt(agent)?,
                    _ => None,
                };
                Ok((rail.has_conversation(agent)?, parked, kept))
            })
            .await?;
        let saved =
            saved && !(matches!(first, First::Saved) && self.saved_without_transcript(id).await?);
        let named = kind == NodeKind::Agent && parked.base.name != crate::name::UNNAMED;
        let own = model.is_some() || effort.is_some();
        let named_engine = engine;
        let resumes = saved && matches!(first, First::Saved);
        let engine = if resumes {
            parked.engine()
        } else {
            named_engine.clone().or_else(|| parked.engine())
        };
        let same = named_engine.is_none() || named_engine == parked.engine();
        let (model, effort) = if !saved && !own && same {
            (parked.model(), parked.effort())
        } else {
            (model, effort)
        };
        let pair = self.choose(role, engine, model, effort).await?;
        if resumes {
            if own {
                let current = models::current();
                let parked_engine = parked.engine();
                let parked_engine = parked_engine.as_deref().unwrap_or(&current);
                if let Some(named) = named_engine.as_deref()
                    && named != parked_engine
                {
                    return Err(RpcError::conflict(format!(
                        "{id} parked a {parked_engine} conversation: restart it on its own engine or reopen it"
                    )));
                }
                let (written_engine, written_model, written_effort, reason) = (
                    named_engine
                        .as_deref()
                        .or(Some(parked_engine))
                        .map(str::to_owned),
                    pair.model.clone().or_else(|| parked.model()),
                    pair.effort.clone().or_else(|| parked.effort()),
                    pair.route_reason.clone(),
                );
                self.shared
                    .on_state(here!(), move |state| {
                        state.rail().set_pair(
                            agent,
                            written_engine.as_deref(),
                            written_model.as_deref(),
                            written_effort.as_deref(),
                            reason.as_deref(),
                        )
                    })
                    .await?;
            }
            return self
                .resume_saved(ctx, id, START_DOOR_ACK_BOUND, permission_mode, size)
                .await;
        }
        let carried = models::adapter(Some(&pair.engine))?.delivers_prompt();
        let given = role == Role::Door
            && kind == NodeKind::Workstream
            && matches!(&first, First::Prompt(text) if !text.is_empty());
        let first = match first {
            First::Saved | First::Fresh => kept,
            First::Reserved(_) if !carried => Some(String::new()),
            First::Prompt(text) | First::Reserved(text) => Some(text),
        };
        if self.attach_live(id).await {
            ctx.emit(EventData::RailChanged);
            if given {
                return Err(RpcError::conflict(format!(
                    "{id} is already active; its prompt was not delivered"
                )));
            }
            return self.shared.node_on_core(id).await;
        }
        let listed = self.shared.terminals.list().await;
        let (wire, now) = (id.to_owned(), self.now());
        let order = first.clone().filter(|text| carried && !text.is_empty());
        let attempt = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let id = wire.as_str();
                let mut rail = state.rail();
                let node = rail.node(agent)?;
                if node.kind() != kind {
                    return Err(RpcError::conflict(format!(
                        "{id} has the wrong Rail kind for this start"
                    )));
                }
                let mut runs = state.runs();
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
                    agent,
                    Some(pair.engine.as_str()),
                    pair.model.as_deref(),
                    pair.effort.as_deref(),
                    pair.route_reason.as_deref(),
                )?;
                rail.keep_first_order(agent, order.as_deref())?;
                let attempt = rail.allocate_attempt(agent)?;
                state.shared().wiring.note_start(&pair.engine, now)?;
                state.shared().events.observed.notify_waiters();
                state.shared().clear_launch_stop(id);
                runs.put(
                    id,
                    Slot::Starting {
                        attempt: attempt.clone(),
                        since: (state.shared().clock)(),
                        named,
                        parked: VecDeque::new(),
                    },
                );
                Ok(attempt)
            })
            .await?;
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
            let (wire, started) = (id.to_owned(), attempt);
            self.shared
                .on_state(here!(), move |state| -> Result<(), RpcError> {
                    let mut rail = state.rail();
                    let mut runs = state.runs();
                    if runs
                        .slot(&wire)
                        .is_some_and(|slot| slot.attempt() == started)
                    {
                        runs.forget(&wire);
                        rail.detach_terminal(agent)?;
                        if given {
                            rail.keep_first_order(agent, None)?;
                        }
                    }
                    Ok(())
                })
                .await?;
            ctx.emit(EventData::RailChanged);
            return Err(err);
        }
        ctx.emit(EventData::RailChanged);
        drop(lifecycle);
        if given {
            let outcome = if carried {
                let answered = self.launch_answered(id, &attempt, true);
                tokio::time::timeout(self.shared.first_prompt_bound, answered)
                    .await
                    .map_or(FirstSteerCompletion::Uncertain, |()| {
                        FirstSteerCompletion::Submitted
                    })
            } else {
                self.first_steer_completion(id, &attempt).await?
            };
            match outcome {
                FirstSteerCompletion::Submitted => {}
                FirstSteerCompletion::Refused => {
                    return Err(RpcError::not_accepted(format!(
                        "{id} started, but its prompt was not delivered; send it again"
                    )));
                }
                FirstSteerCompletion::Uncertain => {
                    return Err(RpcError::unknown_outcome(format!(
                        "{id} started, but its prompt has no receipt"
                    )));
                }
            }
        }
        self.shared.node_on_core(id).await
    }
}

pub(super) struct Scan {
    pub(super) interval: Duration,
    pub(super) started: AtomicBool,
    pub(super) doors: Mutex<HashMap<String, String>>,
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
