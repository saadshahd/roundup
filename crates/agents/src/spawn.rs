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
    lean: Option<claude_code::Lean>,
    start_settings: Option<serde_json::Value>,
    extra_dirs: Vec<String>,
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

    pub(super) async fn spawn_in(
        &self,
        ctx: &Ctx,
        params: SpawnParams,
        takes: Option<&Takes>,
    ) -> Result<RailNode, RpcError> {
        let called = tokio::time::Instant::now();
        let named = params.machine.clone();
        let mut request = self.spawn_request(ctx, params)?;
        if let Some(takes) = takes {
            request.parent.clone_from(&takes.parent);
            request.spawner = None;
            request.before.clone_from(&takes.before);
            if let Some(fresh) = &takes.fresh {
                request.spawn_prompt = Some(fresh.details.clone());
                request.role = fresh.role;
            }
        }
        if let Some(machine) = &named {
            self.shared.terminals.require_reachable(machine).await?;
        }
        if request.role == Some(contracts::agent::SpawnRole::Mode) {
            self.note_start(&request)?;
            return self.insert_nested_mode(ctx, &request);
        }
        let (dir, retaking) = (self.dir.clone(), takes.is_some());
        let (request, inserted) = self
            .shared
            .on_core(here!(), move |shared| {
                let mut rail = shared.rail();
                let inserted = match Self::repeated_spawn(shared, &rail, &request, retaking) {
                    Ok(Some(first)) => Ok(Err(first)),
                    Ok(None) => Self::insert_spawned(shared, &dir, &mut rail, &request).map(Ok),
                    Err(err) => Err(err),
                };
                (request, inserted)
            })
            .await;
        let inserted = inserted?;
        let (id, attempt) = match inserted {
            Ok(inserted) => inserted,
            Err(first) => return self.answer_spawn(&first, called),
        };
        if let Some(from) = takes.and_then(|takes| takes.inherits.as_deref()) {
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
        self.answer_spawn(&id, called)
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

    async fn forget_start(&self, id: &str, attempt: &Ordinal) -> Result<Option<bool>, RpcError> {
        let (id, attempt) = (id.to_owned(), attempt.clone());
        self.shared
            .on_core(here!(), move |shared| {
                let mut rail = shared.rail();
                let mut runs = shared.runs();
                if !runs.slot(&id).is_some_and(|slot| slot.attempt() == attempt) {
                    return Ok(None);
                }
                runs.forget(&id);
                shared.events.observed.notify_waiters();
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

    fn answer_spawn(&self, id: &str, called: tokio::time::Instant) -> Result<RailNode, RpcError> {
        if called.elapsed() < rpc::CALL_TIMEOUT
            && let Some(call) = self
                .shared
                .runs()
                .agent_mut(id)
                .and_then(|agent| agent.facts.spawned.as_mut())
        {
            call.heard = true;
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

    pub(super) fn spawn_request(
        &self,
        ctx: &Ctx,
        mut params: SpawnParams,
    ) -> Result<SpawnRequest, RpcError> {
        let size = self.check_spawner(ctx, &mut params)?;
        self.read_relative_cwd(ctx, &mut params)?;
        check_pin(params.pin.as_ref())?;
        let by_agent = ctx.actor.kind == ActorKind::Agent;
        let mode = params.role == Some(contracts::agent::SpawnRole::Mode);
        let lean = if mode {
            None
        } else {
            self.lean_of(&mut params, by_agent)?
        };
        let role = order::check_role(
            params.role,
            by_agent,
            by_agent && !mode && params.prompt.is_some() && params.launch.order.is_none(),
        )?;
        if mode {
            self.mode_of(ctx, &params)?;
        }
        let home = self.dirs_home(ctx, &params.cwd);
        dirs::check(&params.launch.extra_dirs, params.engine.as_deref(), &home)?;
        let engine = params.engine.take();
        let parent = by_agent
            .then(|| self.shared.node(&ctx.actor.id).ok())
            .flatten()
            .and_then(|node| node.engine());
        let pair = self.choose_child(&mut params.launch, lean.as_ref(), engine, parent)?;
        let (mode_prompt, (order, spawn_prompt)) = if mode {
            (params.prompt.take(), (None, None))
        } else {
            (
                None,
                order::order_of(params.prompt, params.launch.order, by_agent)?,
            )
        };
        if let Some(order) = &order {
            order::check_fits(order, spawn_prompt.as_deref(), params.pin.as_ref(), role)?;
        }
        let given = params
            .name
            .as_deref()
            .map(name::given)
            .transpose()
            .map_err(|reason| RpcError::new(code::INVALID_PARAMS, reason))?;
        Ok(SpawnRequest {
            by_user_named: given.is_some()
                && ctx.actor.kind == ActorKind::User
                && params.app_named != Some(true),
            settle_name: given.is_some() && !(params.app_named == Some(true) && !by_agent),
            given,
            parent: params.launch.parent,
            visibility: params.launch.visibility.unwrap_or_default(),
            role,
            order,
            spawn_prompt,
            spawner: by_agent.then(|| ctx.actor.id.clone()),
            pair,
            lean,
            start_settings: params.launch.settings,
            extra_dirs: params.launch.extra_dirs,
            start_attribution: params.start_attribution,
            size,
            cwd: params.cwd,
            branch: params.worktree.clone().map(|w| w.branch),
            base: params.worktree.and_then(|w| w.base),
            machine: match params.machine {
                Some(machine) => Some(machine),
                None => self.shared.rail().get_machine()?,
            },
            permission: params.permission_mode.into(),
            before: None,
            mode_prompt,
            pin: params.pin,
        })
    }

    fn mode_of(&self, ctx: &Ctx, params: &SpawnParams) -> Result<(), RpcError> {
        let refuse = |reason: &str| Err(RpcError::new(code::INVALID_PARAMS, reason.to_owned()));
        let caller = self.shared.node(&ctx.actor.id)?;
        if caller.kind() != NodeKind::Agent || caller.parent.is_some() {
            return Err(RpcError::conflict(
                "a Mode starts only under a root Agent outside any Workstream",
            ));
        }
        if params.launch.order.is_some() {
            return refuse("a Mode takes a first prompt, not an order");
        }
        if params.scout.is_some() || params.extras.is_some() {
            return refuse("a Mode launches with the user's whole setup: no scout or extras");
        }
        if params
            .name
            .as_deref()
            .is_none_or(|name| name.trim().is_empty())
        {
            return refuse("a Mode needs a name");
        }
        match params.prompt.as_deref() {
            Some(prompt) if !prompt.trim().is_empty() => {
                if prompt.chars().count() > contracts::agent::MODE_PROMPT_MAX {
                    return refuse("the Mode prompt is too long");
                }
            }
            _ => return refuse("a Mode needs a first prompt"),
        }
        Ok(())
    }

    fn insert_nested_mode(&self, ctx: &Ctx, request: &SpawnRequest) -> Result<RailNode, RpcError> {
        let mut rail = self.shared.rail();
        let id = Self::insert_node(&self.dir, &mut rail, request)?.base.id;
        if request.given.is_some() {
            rail.set_user_named(crate::rail::agent_id(&id)?)?;
        }
        drop(rail);
        ctx.emit(EventData::RailChanged);
        self.shared.node(&id)
    }

    fn check_spawner(&self, ctx: &Ctx, params: &mut SpawnParams) -> Result<(u16, u16), RpcError> {
        if params.start_attribution.is_some() && ctx.actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(
                "an Extension may not supply start attribution",
            ));
        }
        if params.launch.visibility == Some(contracts::agent::RailVisibility::Internal) {
            let rail = self.shared.rail();
            if ctx.actor.kind == ActorKind::Agent
                && rail.node(crate::rail::agent_id(&ctx.actor.id)?)?.kind() != NodeKind::Workstream
            {
                return Err(RpcError::forbidden(
                    "only a Door may start internal children",
                ));
            }
        }
        let size = self.terminal_size(params.cols, params.rows)?;
        models::check_engine(params.engine.as_deref())?;
        self.check_on(params.engine.as_deref())?;
        models::check_permissions(&ctx.actor, params.permission_mode)?;
        if let Some(settings) = &params.launch.settings {
            if ctx.actor.kind == ActorKind::Agent {
                return Err(RpcError::forbidden(
                    "only the user or the Project's program starts an Agent with settings",
                ));
            }
            claude_code::start_settings::check(settings)?;
        }
        if ctx.actor.kind == ActorKind::Agent {
            let agent = self
                .shared
                .rail()
                .node(crate::rail::agent_id(&ctx.actor.id)?)
                .is_ok();
            if !agent {
                return Err(RpcError::forbidden(format!(
                    "{} is not an Agent and may not start an Agent",
                    ctx.actor.id
                )));
            }
            params.launch.parent = Some(ctx.actor.id.clone());
        } else if let Some(parent) = &params.launch.parent
            && self
                .shared
                .rail()
                .node(crate::rail::agent_id(parent)?)?
                .kind()
                == NodeKind::Agent
        {
            return Err(RpcError::conflict(format!(
                "{parent} is an Agent: only an Agent's own start nests under it"
            )));
        }
        Ok(size)
    }

    fn read_relative_cwd(&self, ctx: &Ctx, params: &mut SpawnParams) -> Result<(), RpcError> {
        if params.cwd.is_empty() {
            if ctx.actor.kind != ActorKind::Agent {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "cwd is required; use the project folder {}",
                        self.project_dir().display()
                    ),
                ));
            }
            params.cwd = ".".to_owned();
        }
        let given = Path::new(&params.cwd);
        if given.is_absolute() || ctx.actor.kind != ActorKind::Agent {
            return Ok(());
        }
        let base = {
            let node = self.shared.node(&ctx.actor.id)?;
            node.worktree()
                .map(|worktree| worktree.path)
                .or_else(|| match self.shared.runs().slot(&ctx.actor.id) {
                    Some(Slot::Running(run)) => Some(run.cwd().to_owned()),
                    _ => None,
                })
        }
        .ok_or_else(|| {
            RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "cwd {} is relative and {} has no folder to read it against; pass an absolute cwd",
                    params.cwd, ctx.actor.id
                ),
            )
        })?;
        let joined = Path::new(&base).join(given);
        let project = self.project_dir();
        let real = joined.canonicalize().unwrap_or_else(|_| joined.clone());
        let real_project = project
            .canonicalize()
            .unwrap_or_else(|_| project.to_owned());
        let inside = real.starts_with(&real_project)
            || self
                .worktree_roots()?
                .iter()
                .any(|root| root.canonicalize().is_ok_and(|root| real.starts_with(root)));
        if !inside {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "cwd {} read against {} is {}, outside the project folder {}",
                    params.cwd,
                    base,
                    real.display(),
                    real_project.display()
                ),
            ));
        }
        params.cwd = real.to_string_lossy().into_owned();
        Ok(())
    }

    fn dirs_home(&self, ctx: &Ctx, cwd: &str) -> PathBuf {
        let worktree = (ctx.actor.kind == ActorKind::Agent)
            .then(|| self.shared.node(&ctx.actor.id).ok())
            .flatten()
            .and_then(|node| node.worktree());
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

    fn insert_node(
        dir: &Path,
        rail: &mut rail::Rail,
        request: &SpawnRequest,
    ) -> Result<RailNode, RpcError> {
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
        if let Some(lean) = &request.lean {
            Launcher::save_lean(dir, &node.id, lean)?;
        }
        if let Some(settings) = &request.start_settings {
            Launcher::save_start_settings(dir, &node.id, settings)?;
        }
        if !request.extra_dirs.is_empty() {
            Launcher::save_extra_dirs(dir, &node.id, &request.extra_dirs)?;
        }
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
        dir: &Path,
        rail: &mut rail::Rail,
        request: &SpawnRequest,
    ) -> Result<(String, Ordinal), RpcError> {
        let node = Self::insert_node(dir, rail, request)?;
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
                .on_core(here!(), move |shared| {
                    let rail = shared.rail();
                    let node = rail.node(crate::rail::agent_id(&target)?)?;
                    let saved_cwd = match shared.runs().slot(&target) {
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
                    .on_core(here!(), move |shared| {
                        shared.rail().node(crate::rail::agent_id(&target)?)?;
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
            .on_core(here!(), move |shared| {
                shared.rail().node(crate::rail::agent_id(&wire)?)
            })
            .await?;
        models::adapter(node.engine().as_deref())
    }
    fn first_prompt(
        &self,
        id: &str,
        attempt: &Ordinal,
        first: Option<String>,
    ) -> Result<(RailNode, Option<String>), RpcError> {
        let mut rail = self.shared.rail();
        let node = rail.node(crate::rail::agent_id(id)?)?;
        let spawn_prompt = rail.spawn_prompt(crate::rail::agent_id(id)?)?;
        let mut prompt = order::first_input(
            first,
            node.work().as_ref(),
            spawn_prompt.as_deref(),
            rail.pin(crate::rail::agent_id(id)?)?.as_ref(),
            rail.order_revision(crate::rail::agent_id(id)?)?.is_some(),
            attempt,
        );
        if let (Some(text), Some(revision)) =
            (&prompt, rail.order_revision(crate::rail::agent_id(id)?)?)
        {
            let (delivery, kept) =
                rail.prepare_hinted(crate::rail::agent_id(id)?, &revision, attempt, text, true)?;
            rail.stamp_instruction(&delivery, (self.shared.clock)())?;
            prompt = Some(kept);
        }
        Ok((node, prompt))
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
        let (_, prompt) = self.first_prompt(id, attempt, first)?;
        let record = self.shared.worktree_of(id)?;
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
        let prompts = self.shared.finish_starting(id, attempt, |named| {
            Run::starting(
                adapter,
                Arc::clone(&self.shared.clock),
                attempt.clone(),
                spawned.id.clone(),
                effective_cwd.to_string_lossy().into_owned(),
                prompt,
                startup_context,
                named,
            )
        });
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
                .on_core(here!(), move |shared| {
                    Ok::<_, RpcError>(
                        shared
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
        let spawned = self.shared.terminals.spawn_labelled(spawn, labels).await?;
        if attach == Attach::Now {
            let attached = (|| {
                let (target, terminal) = (id.to_owned(), spawned.id.clone());
                self.shared.on_core(here!(), move |shared| {
                    shared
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
            let attached = attached
                .map_err(RpcError::from)
                .and_then(|()| self.save_owner(id, &spawned.id, socket));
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
        let prompts = self.shared.finish_starting(id, &attempt, |named| {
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
