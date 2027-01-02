#![deny(clippy::fn_params_excessive_bools, clippy::too_many_lines)]

use super::*;
use crate::core::here;
use backon::{ConstantBuilder, Retryable};
use claude_code::Permission;
use handoff::Takes;
use rail::NewAgent;

mod dirs;
#[cfg(test)]
mod idle_tests;
mod request;
mod start;

#[derive(Clone, Copy)]
pub(super) enum Origin<'a> {
    Fresh,
    Resume(&'a str),
    Offshoot(&'a str),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Attach {
    Now,
    AfterAck,
}

#[derive(Clone, Copy)]
pub(super) struct Launch<'a> {
    pub id: &'a str,
    pub attempt: &'a Ordinal,
    pub cwd: &'a Path,
    pub origin: Origin<'a>,
    pub attach: Attach,
    pub permission: Permission,
    pub size: (u16, u16),
    pub branch: Option<&'a str>,
    pub base: Option<&'a str>,
    pub prompt: Option<&'a str>,
}

pub(super) struct SpawnRequest {
    pub(super) given: Option<String>,
    pub(super) parent: Option<String>,
    visibility: contracts::agent::RailVisibility,
    role: Option<contracts::agent::SpawnRole>,
    pub(super) order: Option<Order>,
    pub(super) spawn_prompt: Option<String>,
    pub(super) spawner: Option<String>,
    pair: models::Resolved,
    pub(super) lean: Option<claude_code::Lean>,
    pub(super) start_settings: Option<serde_json::Value>,
    pub(super) extra_dirs: Vec<String>,
    start_attribution: Option<contracts::agent::StartAttribution>,
    by_user_named: bool,
    settle_name: bool,
    pub(super) size: (u16, u16),
    cwd: String,
    pub(super) branch: Option<String>,
    base: Option<String>,
    machine: Option<String>,
    pub(super) permission: Permission,
    before: Option<String>,
    mode_prompt: Option<String>,
    pin: Option<contracts::agent::Pin>,
}

fn check_pin(pin: Option<&contracts::agent::Pin>) -> Result<(), RpcError> {
    match pin {
        Some(pin) if pin.chars() > contracts::agent::Pin::MAX_CHARS => Err(RpcError::new(
            code::INVALID_PARAMS,
            format!(
                "the pin holds {} characters; at most {} fit",
                pin.chars(),
                contracts::agent::Pin::MAX_CHARS
            ),
        )),
        _ => Ok(()),
    }
}

const START_RETRY: std::time::Duration = std::time::Duration::from_millis(250);
const ATTACH_RETRY: Duration = Duration::from_secs(1);
const ATTACH_RETRIES: usize = 10;

impl Agents {
    pub fn project_dir(&self) -> &Path {
        &self.shared.project_dir
    }

    pub(super) async fn spawn(&self, ctx: &Ctx, params: SpawnParams) -> Result<RailNode, RpcError> {
        self.spawn_in(ctx, params, None).await
    }

    async fn take_worktree(&self, from: &str, id: &str) -> Result<(), RpcError> {
        let (wire, to) = (from.to_owned(), crate::rail::agent_id(id)?);
        self.shared
            .on_state(here!(), move |state| -> Result<(), RpcError> {
                let mut rail = state.rail();
                let from = crate::rail::agent_id(&wire)?;
                if let Some(tree) = rail.node(from)?.worktree() {
                    let location = rail.worktree_location(from)?;
                    rail.set_worktree(to, &tree, location.as_ref())?;
                }
                Ok(())
            })
            .await
    }

    pub(super) async fn spawn_in(
        &self,
        ctx: &Ctx,
        params: SpawnParams,
        takes: Option<&Takes>,
    ) -> Result<RailNode, RpcError> {
        let called = tokio::time::Instant::now();
        let named = params.machine.clone();
        let mut request = self.spawn_request(ctx, params).await?;
        if let Some(takes) = takes {
            request.parent.clone_from(&takes.parent);
            request.spawner = None;
            request.before.clone_from(&takes.before);
            if let Some(fresh) = &takes.fresh {
                request.spawn_prompt.clone_from(&fresh.details);
                request.role = fresh.role;
            }
        }
        if let Some(machine) = &named {
            self.shared.terminals.require_reachable(machine).await?;
        }
        if request.role == Some(contracts::agent::SpawnRole::Mode) {
            self.note_start(&request)?;
            return self.insert_nested_mode(ctx, request).await;
        }
        let retaking = takes.is_some();
        let (request, inserted) = self
            .shared
            .on_state(here!(), move |state| {
                let mut rail = state.rail();
                let inserted = match Self::repeated_spawn(state, &rail, &request, retaking) {
                    Ok(Some(first)) => Ok(Err(first)),
                    Ok(None) => Self::insert_spawned(state.shared(), &mut rail, &request).map(Ok),
                    Err(err) => Err(err),
                };
                (request, inserted)
            })
            .await;
        let inserted = inserted?;
        let (id, attempt) = match inserted {
            Ok(inserted) => inserted,
            Err(first) => return self.answer_spawn(&first, called).await,
        };
        let request = Box::pin(self.write_files(&id, &attempt, request)).await?;
        if let Some(from) = takes.and_then(|takes| takes.inherits.as_deref()) {
            self.take_worktree(from, &id).await?;
            self.move_todos(ctx, from, &id).await;
        }
        ctx.emit(EventData::RailChanged);
        let launch = || Launch {
            id: &id,
            attempt: &attempt,
            cwd: Path::new(&request.cwd),
            origin: Origin::Fresh,
            attach: Attach::Now,
            permission: request.permission,
            size: request.size,
            branch: request.branch.as_deref(),
            base: request.base.as_deref(),
            prompt: None,
        };
        let mut started = match self.note_start(&request) {
            Ok(()) => self.run_agent(launch(), None, true).await.map(drop),
            Err(err) => Err(err),
        };
        if started.is_err()
            && request.branch.is_some()
            && !self
                .shared
                .ending
                .launch_stops
                .lock()
                .is_ok_and(|stops| stops.contains_key(&id))
            && self.shared.worktree_of(&id)?.is_some()
        {
            tokio::time::sleep(START_RETRY).await;
            started = self.run_agent(launch(), None, true).await.map(drop);
        }
        let failed = match started {
            Ok(()) => None,
            Err(mut err) => {
                self.shared.clear_launch_stop(&id);
                let forgotten = self.forget_start(&id, &attempt).await?;
                if forgotten == Some(false) && request.start_attribution.is_some() {
                    self.mark_start_failed(ctx, &id, &mut err, request.start_attribution.as_ref())?;
                }
                Some(err)
            }
        };
        if let Some(err) = failed {
            if let Some(from) = takes.and_then(|takes| takes.inherits.as_deref()) {
                self.move_todos(ctx, &id, from).await;
            }
            ctx.emit(EventData::RailChanged);
            return Err(err);
        }
        if request.start_attribution.is_some() {
            Self::touch_creation(ctx, &id, request.start_attribution.as_ref())?;
        }
        ctx.emit(EventData::RailChanged);
        self.answer_spawn(&id, called).await
    }

    fn mark_start_failed(
        &self,
        ctx: &Ctx,
        id: &str,
        err: &mut RpcError,
        attribution: Option<&contracts::agent::StartAttribution>,
    ) -> Result<(), RpcError> {
        let path = self.project_dir().to_string_lossy().into_owned();
        let cause = err.message.clone();
        err.message =
            format!("start failed for {path} row {id}: {cause}; inspect this row before retrying");
        err.data = Some(contracts::RpcErrorData::StartFailed {
            path,
            id: id.to_owned(),
            cause,
        });
        Self::touch_creation(ctx, id, attribution)
    }

    pub(super) async fn forget_start(
        &self,
        id: &str,
        attempt: &Ordinal,
    ) -> Result<Option<bool>, RpcError> {
        let (id, attempt) = (id.to_owned(), attempt.clone());
        self.shared
            .on_state(here!(), move |state| {
                let mut rail = state.rail();
                let mut runs = state.runs();
                if !runs.slot(&id).is_some_and(|slot| slot.attempt() == attempt) {
                    return Ok(None);
                }
                runs.forget(&id);
                state.shared().events.observed.notify_waiters();
                let bare = rail.node(crate::rail::agent_id(&id)?)?.worktree().is_none();
                if bare {
                    report_undo(
                        "remove the Agent from the Rail",
                        rail.remove(crate::rail::agent_id(&id)?),
                    );
                }
                Ok::<_, RpcError>(Some(bare))
            })
            .await
    }

    async fn answer_spawn(
        &self,
        id: &str,
        called: tokio::time::Instant,
    ) -> Result<RailNode, RpcError> {
        if called.elapsed() < rpc::CALL_TIMEOUT {
            let id = id.to_owned();
            self.shared
                .on_state(here!(), move |state| {
                    if let Some(call) = state
                        .runs()
                        .agent_mut(&id)
                        .and_then(|agent| agent.facts.spawned.as_mut())
                    {
                        call.heard = true;
                    }
                })
                .await;
        }
        self.shared.node(id)
    }

    pub(super) fn note_start(&self, request: &SpawnRequest) -> Result<(), RpcError> {
        self.shared
            .wiring
            .note_start(&request.pair.engine, self.now())
    }

    async fn move_todos(&self, ctx: &Ctx, from: &str, to: &str) {
        if let Err(err) = self
            .shared
            .wiring
            .hand_over_todos(ctx.actor.clone(), from.to_owned(), to.to_owned())
            .await
        {
            log::warn!(
                "agents: Todos of {from} not handed to {to}: {}",
                err.message
            );
        }
    }

    async fn insert_nested_mode(
        &self,
        ctx: &Ctx,
        request: SpawnRequest,
    ) -> Result<RailNode, RpcError> {
        let dir = self.dir.clone();
        let id = self
            .shared
            .on_state(here!(), move |state| -> Result<String, RpcError> {
                let mut rail = state.rail();
                let id = Self::insert_node(&mut rail, &request)?.base.id;
                Self::save_files(&dir, &id, &request)?;
                if request.given.is_some() {
                    rail.set_user_named(crate::rail::agent_id(&id)?)?;
                }
                Ok(id)
            })
            .await?;
        ctx.emit(EventData::RailChanged);
        self.shared.node(&id)
    }

    async fn dirs_home(&self, ctx: &Ctx, cwd: &str) -> PathBuf {
        let node = if ctx.actor.kind == ActorKind::Agent {
            self.shared.node_on_core(&ctx.actor.id).await.ok()
        } else {
            None
        };
        let worktree = node.and_then(|node| node.worktree());
        PathBuf::from(worktree.map_or_else(|| cwd.to_owned(), |worktree| worktree.path))
    }

    fn lean_of(
        &self,
        params: &mut SpawnParams,
        by_agent: bool,
    ) -> Result<Option<claude_code::Lean>, RpcError> {
        if !by_agent && (params.scout == Some(true) || params.extras.is_some()) {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "scout and extras are for an Agent's start: the user's own Agents keep the full setup",
            ));
        }
        let lean = by_agent.then(|| claude_code::Lean {
            scout: params.scout == Some(true),
            extras: params.extras.take().unwrap_or_default(),
            fresh_brief: false,
        });
        if let Some(lean) = &lean {
            claude_code::extras::resolve(
                &self.launcher.extras_sources(self.project_dir()),
                &lean.extras,
            )?;
        }
        Ok(lean)
    }

    fn insert_node(rail: &mut rail::Rail, request: &SpawnRequest) -> Result<RailNode, RpcError> {
        let name = match &request.given {
            Some(given) => {
                let taken = rail
                    .tree()?
                    .into_iter()
                    .filter(|node| node.parent == request.parent)
                    .map(|node| node.base.name)
                    .collect::<Vec<_>>();
                name::unique(given, taken.iter().map(String::as_str))
            }
            None => name::UNNAMED.to_owned(),
        };
        let node = rail.insert_agent(NewAgent {
            name: &name,
            parent: request.parent.as_deref(),
            work: request.order.as_ref(),
            start_attribution: request.start_attribution.as_ref(),
            visibility: request.visibility,
            spawn_prompt: request.spawn_prompt.as_deref(),
            spawner: request.spawner.as_deref(),
            role: request
                .role
                .filter(|role| *role != contracts::agent::SpawnRole::Mode),
            engine: Some(request.pair.engine.as_str()),
            model: request.pair.model.as_deref(),
            effort: request.pair.effort.as_deref(),
            route_reason: request.pair.route_reason.as_deref(),
            mode_prompt: request.mode_prompt.as_deref(),
            pin: request.pin.as_ref(),
            machine: request.machine.as_deref(),
        })?;
        if let Some(before) = &request.before {
            rail.take_place(
                crate::rail::agent_id(&node.id)?,
                crate::rail::agent_id(before)?,
            )?;
        }
        Ok(node)
    }

    pub(super) fn insert_spawned(
        shared: &Shared,
        rail: &mut rail::Rail,
        request: &SpawnRequest,
    ) -> Result<(String, Ordinal), RpcError> {
        let node = Self::insert_node(rail, request)?;
        let attempt = rail.allocate_attempt(crate::rail::agent_id(&node.id)?)?;
        shared.mark_starting(&node.id, attempt.clone());
        if request.by_user_named {
            rail.set_user_named(crate::rail::agent_id(&node.id)?)?;
        }
        if let Some(agent) = shared.runs().agent_mut(&node.id) {
            if request.settle_name {
                agent.slot.settle_name();
            }
            agent.facts.spawned = Some(agent::SpawnCall {
                name: request.given.clone(),
                order: request.order.clone(),
                prompt: request.spawn_prompt.clone(),
                branch: request.branch.clone(),
                heard: false,
            });
        }
        Ok((node.base.id, attempt))
    }

    pub(super) async fn run(&self, ctx: &Ctx, params: RunParams) -> Result<Opened, RpcError> {
        let RunParams {
            id,
            command,
            cwd,
            cols,
            rows,
        } = params;
        let size = self.terminal_size(cols, rows)?;
        if command.is_empty() {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                "command must not be empty",
            ));
        }
        let (node, saved_cwd) = {
            let target = id.clone();
            self.shared
                .on_state(here!(), move |state| {
                    let rail = state.rail();
                    let node = rail.node(crate::rail::agent_id(&target)?)?;
                    let saved_cwd = match state.runs().slot(&target) {
                        Some(Slot::Running(run)) => Some(run.cwd().to_owned()),
                        _ => None,
                    };
                    Ok::<_, RpcError>((node, saved_cwd))
                })
                .await?
        };
        if node.kind() != NodeKind::Agent {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("{id} is not an Agent"),
            ));
        }
        self.shared
            .guard_reach_on_core(&ctx.actor, &id, true)
            .await?;
        let cwd = cwd
            .or_else(|| node.worktree().map(|worktree| worktree.path))
            .or(saved_cwd)
            .unwrap_or_else(|| self.project_dir().to_string_lossy().into_owned());
        let spawned = self
            .shared
            .terminals
            .spawn_owned(
                TerminalSpawn {
                    cwd,
                    command: Some(command),
                    env: BTreeMap::new(),
                    unset: Vec::new(),
                    cols: size.0,
                    rows: size.1,
                    machine: None,
                },
                &id,
            )
            .await?;
        ctx.touch(contracts::Verb::Wrote, &format!("agent:{id}"))?;
        Ok(Opened {
            terminal_id: spawned.id,
        })
    }

    pub(super) async fn open_terminal(&self, params: OpenParams) -> Result<Opened, RpcError> {
        let OpenParams {
            workstream,
            cols,
            rows,
        } = params;
        let size = self.terminal_size(cols, rows)?;
        let (owner, cwd) = match workstream {
            Some(workstream) => {
                let target = workstream.clone();
                self.shared
                    .on_state(here!(), move |state| {
                        state.rail().node(crate::rail::agent_id(&target)?)?;
                        Ok::<_, RpcError>(())
                    })
                    .await?;
                let cwd = self.dir_of(&workstream).await?;
                (workstream, cwd)
            }
            None => {
                let project = self.project_dir().to_string_lossy().into_owned();
                (project.clone(), project)
            }
        };
        let shell = self.shared.shell.clone();
        let spawned = self
            .shared
            .terminals
            .spawn_user_shell(
                &cwd,
                &shell,
                &owner,
                &self.project_dir().to_string_lossy(),
                &self.dir.to_string_lossy(),
                size,
            )
            .await?;
        Ok(Opened {
            terminal_id: spawned.id,
        })
    }

    pub(super) async fn adapter_of(&self, id: &str) -> Result<models::Adapter, RpcError> {
        let wire = id.to_owned();
        let node = self
            .shared
            .on_state(here!(), move |state| {
                state.rail().node(crate::rail::agent_id(&wire)?)
            })
            .await?;
        models::adapter(node.engine().as_deref())
    }
    async fn first_prompt(
        &self,
        id: &str,
        attempt: &Ordinal,
        first: Option<String>,
    ) -> Result<(RailNode, Option<String>), RpcError> {
        let (id, attempt) = (id.to_owned(), attempt.clone());
        self.shared
            .on_state(here!(), move |state| {
                let mut rail = state.rail();
                let node = rail.node(crate::rail::agent_id(&id)?)?;
                if let Some(kept) =
                    rail.first_instruction_text(crate::rail::agent_id(&id)?, &attempt)?
                {
                    return Ok((node, Some(kept)));
                }
                let spawn_prompt = rail.spawn_prompt(crate::rail::agent_id(&id)?)?;
                let mut prompt = order::first_input(
                    first,
                    node.work().as_ref(),
                    spawn_prompt.as_deref(),
                    rail.pin(crate::rail::agent_id(&id)?)?.as_ref(),
                    rail.order_revision(crate::rail::agent_id(&id)?)?.is_some(),
                    &attempt,
                );
                if let (Some(text), Some(revision)) =
                    (&prompt, rail.order_revision(crate::rail::agent_id(&id)?)?)
                {
                    let (delivery, kept) = rail.prepare_hinted(
                        crate::rail::agent_id(&id)?,
                        &revision,
                        &attempt,
                        text,
                        true,
                    )?;
                    rail.stamp_instruction(&delivery, (state.shared().clock)())?;
                    prompt = Some(kept);
                }
                Ok((node, prompt))
            })
            .await
    }

    #[async_recursion::async_recursion]
    pub(super) async fn run_agent<'a: 'async_recursion>(
        &self,
        launch: Launch<'a>,
        first: Option<String>,
        startup_context: bool,
    ) -> Result<String, RpcError> {
        let (id, attempt, cwd) = (launch.id, launch.attempt, launch.cwd);
        let adapter = self.adapter_of(id).await?;
        let (_, prompt) = self.first_prompt(id, attempt, first).await?;
        let record = self.shared.worktree_on_core(id).await?;
        if let Some(record) = &record
            && !self
                .shared
                .git
                .at(record.location.as_ref(), self.project_dir())
                .0
                .is_dir(&record.path)
        {
            return Err(worktree::WorktreeError::Missing(record.path.display().to_string()).into());
        }
        let mut retained = record.map(|w| w.path);
        let mut provisioned = None;
        match (retained.is_some(), launch.branch) {
            (false, Some(branch)) => {
                let (mapped, made) = self.provision_branch(id, cwd, branch, launch.base).await?;
                match made {
                    Some(made) => provisioned = Some((mapped, made)),
                    None => retained = Some(mapped),
                }
            }
            (false, None) => provisioned = self.provision_worktree(id, cwd).await?,
            (true, _) => {}
        }
        let effective_cwd = provisioned.as_ref().map_or_else(
            || retained.unwrap_or_else(|| cwd.to_owned()),
            |(cwd, _)| cwd.clone(),
        );
        let spawned = match self
            .start(Launch {
                cwd: &effective_cwd,
                prompt: prompt.as_deref(),
                ..launch
            })
            .await
        {
            Ok(spawned) => spawned,
            Err(err) => {
                report_undo(
                    "delete the Agent's settings file",
                    crate::models::discard_launch(&self.dir, id),
                );
                if let Some((_, worktree)) = provisioned {
                    self.discard_worktree(id, worktree).await;
                }
                return Err(err);
            }
        };
        let had_prompt = prompt.is_some();
        let cwd = effective_cwd.to_string_lossy().into_owned();
        let prompts = self
            .finish_started(
                id,
                attempt,
                adapter,
                spawned.id.clone(),
                cwd,
                prompt,
                startup_context,
            )
            .await;
        let prompts = match prompts {
            Ok(prompts) => prompts,
            Err(err) => {
                report_undo(
                    "kill obsolete start Terminal",
                    self.shared.terminals.kill(&spawned.id).await,
                );
                return Err(err);
            }
        };
        if let Some(actor) = self.shared.launch_stopped(id) {
            let stopped = self.shared.stop(actor, id).await;
            if let Err(err) = stopped {
                log::warn!("agents: could not close {id} after a stop during its launch: {err}");
            }
            return Ok(spawned.id);
        }
        if had_prompt && let Err(err) = self.shared.save_input_started(id, attempt) {
            log::warn!("agents: could not persist the first input of {id}: {err}");
        }
        self.shared
            .bound_first_prompt(id, attempt, (self.shared.clock)());
        for prompt in prompts {
            self.shared.steer_first_prompt(id, attempt, prompt);
        }
        tokio::spawn(watch(
            Arc::clone(&self.shared),
            id.to_owned(),
            attempt.clone(),
            spawned.events,
        ));
        Ok(spawned.id)
    }

    pub(super) async fn spawn_behind(
        &self,
        id: &str,
        spawn: TerminalSpawn,
        attach: Attach,
    ) -> Result<terminal::Spawned, RpcError> {
        let attempt = {
            let target = id.to_owned();
            self.shared
                .on_state(here!(), move |state| {
                    Ok::<_, RpcError>(
                        state
                            .rail()
                            .node(crate::rail::agent_id(&target)?)?
                            .attempt()
                            .map(|attempt| attempt.to_string())
                            .unwrap_or_default(),
                    )
                })
                .await?
        };
        let socket = rpc::socket_path().ok();
        let inbox = self.launcher.socket_path(id).map_err(RpcError::internal)?;
        let labels = terminal::reconcile::labels(
            &self.project_dir().to_string_lossy(),
            id,
            &attempt,
            socket.as_deref(),
            Some(&inbox),
        );
        self.shared
            .keep_record()
            .await
            .map_err(|err| RpcError::internal(err.message))?;
        let spawned = self.shared.terminals.spawn_labelled(spawn, labels).await?;
        if attach == Attach::Now {
            let attached = (|| {
                let (target, terminal) = (id.to_owned(), spawned.id.clone());
                self.shared.on_state(here!(), move |state| {
                    state
                        .rail()
                        .attach_terminal(crate::rail::agent_id(&target)?, &terminal)
                })
            })
            .retry(
                ConstantBuilder::default()
                    .with_delay(ATTACH_RETRY)
                    .with_max_times(ATTACH_RETRIES),
            )
            .when(crate::rail::error::StoreError::busy)
            .await;
            let attached = match attached {
                Ok(()) => self.save_owner_on_core(id, &spawned.id, socket).await,
                Err(err) => Err(RpcError::from(err)),
            };
            if let Err(err) = attached {
                report_undo(
                    "kill the Agent's Terminal",
                    self.shared.terminals.kill(&spawned.id).await,
                );
                return Err(err);
            }
        }
        Ok(spawned)
    }
}

impl Agents {
    #[allow(clippy::too_many_arguments)]
    async fn finish_started(
        &self,
        id: &str,
        attempt: &Ordinal,
        adapter: crate::models::Adapter,
        terminal: String,
        cwd: String,
        prompt: Option<String>,
        startup_context: bool,
    ) -> Result<Vec<String>, RpcError> {
        let clock = Arc::clone(&self.shared.clock);
        let run_attempt = attempt.clone();
        self.shared
            .finish_starting_on_core(id, attempt, move |named| {
                Run::starting(
                    adapter,
                    clock,
                    run_attempt,
                    terminal,
                    cwd,
                    prompt,
                    startup_context,
                    named,
                )
            })
            .await
    }
}

#[cfg(feature = "test-support")]
impl Agents {
    pub fn start_for_test(&self, id: &str, first: Option<String>) -> Result<(), RpcError> {
        self.start_in_terminal_for_test(id, "fixture", None, first)
    }

    pub fn start_in_terminal_for_test(
        &self,
        id: &str,
        terminal_id: &str,
        engine: Option<&str>,
        first: Option<String>,
    ) -> Result<(), RpcError> {
        let adapter = models::adapter(engine)?;
        let (attempt, prompt) = {
            let mut rail = self.shared.rail();
            let agent = crate::rail::agent_id(id)?;
            let node = rail.node(agent)?;
            let attempt = rail.allocate_attempt(agent)?;
            let prompt = order::first_input(
                first,
                node.work().as_ref(),
                rail.spawn_prompt(agent)?.as_deref(),
                rail.pin(agent)?.as_ref(),
                rail.order_revision(agent)?.is_some(),
                &attempt,
            );
            rail.attach_terminal(agent, terminal_id)?;
            (attempt, prompt)
        };
        self.shared.clear_launch_stop(id);
        self.shared.mark_starting(id, attempt.clone());
        let prompts =
            crate::core::State::of(&self.shared).finish_starting(id, &attempt, |named| {
                Run::starting(
                    adapter,
                    Arc::clone(&self.shared.clock),
                    attempt.clone(),
                    terminal_id.to_owned(),
                    self.project_dir().to_string_lossy().into_owned(),
                    prompt,
                    true,
                    named,
                )
            })?;
        for prompt in prompts {
            self.shared.steer_first_prompt(id, &attempt, prompt);
        }
        Ok(())
    }

    pub fn with_launcher_for_test(mut self, launcher: Launcher) -> Self {
        self.launcher = launcher;
        self
    }
}
