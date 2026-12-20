#![deny(clippy::fn_params_excessive_bools, clippy::too_many_lines)]

use super::*;
use claude_code::Permission;
use handoff::Takes;
use rail::NewAgent;

mod dirs;
mod start;

/// Where a launch's conversation comes from.
#[derive(Clone, Copy)]
pub(super) enum Origin<'a> {
    Fresh,
    /// A22: the saved conversation id, added to argv as `--resume <id>`.
    Resume(&'a str),
    /// U7191i: the saved conversation continued as a new session, `--resume <id> --fork-session`.
    Offshoot(&'a str),
}

/// When a launch's Terminal is recorded in the Rail.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Attach {
    Now,
    /// A22's pending resume must not record a `terminal_id` until its launch is acknowledged.
    AfterAck,
}

/// One start of Claude Code for node `id`.
#[derive(Clone, Copy)]
pub(super) struct Launch<'a> {
    pub id: &'a str,
    pub attempt: &'a Ordinal,
    pub cwd: &'a Path,
    pub origin: Origin<'a>,
    pub attach: Attach,
    pub permission: Permission,
    pub size: (u16, u16),
    /// HU8: the branch of the Worktree the Agent starts in.
    pub branch: Option<&'a str>,
    pub base: Option<&'a str>,
    /// OA2: the opening prompt, for an Adapter whose launch carries it.
    pub prompt: Option<&'a str>,
}

/// A spawn after parsing: every value the new Agent starts with.
pub(super) struct SpawnRequest {
    pub(super) given: Option<String>,
    pub(super) parent: Option<String>,
    visibility: contracts::agent::RailVisibility,
    role: Option<contracts::agent::SpawnRole>,
    order: Option<Order>,
    spawn_prompt: Option<String>,
    pub(super) spawner: Option<String>,
    /// U3802: the Engine, Model and Effort the new Agent starts on.
    pair: models::Resolved,
    lean: Option<claude_code::Lean>,
    /// ST1: the settings the starter sent, kept with the Agent.
    start_settings: Option<serde_json::Value>,
    /// SD1: the extra folders the starter named, kept with the Agent.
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
    /// H7200a: the caller's row, which the new Agent takes the place of.
    before: Option<String>,
    /// A7494a: a `mode` spawn's saved first prompt.
    mode_prompt: Option<String>,
    /// A8645e: the pin the parent passed.
    pin: Option<contracts::agent::Pin>,
}

impl Agents {
    /// The Project folder: `.roundup/`'s parent, where its git repository (if any) lives.
    pub fn project_dir(&self) -> &Path {
        &self.shared.project_dir
    }

    /// Put a new Agent in the Rail and start Claude Code for it in a Terminal.
    pub(super) async fn spawn(&self, ctx: &Ctx, params: SpawnParams) -> Result<RailNode, RpcError> {
        self.spawn_in(ctx, params, None).await
    }

    /// `spawn`, taking over the place of `takes` when it names one (H7200a): the new Agent sits
    /// under that row's parent, ahead of it, and has no spawner.
    pub(super) async fn spawn_in(
        &self,
        ctx: &Ctx,
        params: SpawnParams,
        takes: Option<&Takes>,
    ) -> Result<RailNode, RpcError> {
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
            return self.insert_nested_mode(ctx, &request);
        }
        if let Some(first) = self.repeated_spawn(&request, takes)? {
            return Ok(first);
        }
        let (id, attempt) = self.insert_spawned(&request)?;
        // U6000e: the starting row is published before the worktree, config and launch steps.
        ctx.emit(EventData::RailChanged);
        match self
            .run_agent(
                Launch {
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
                },
                None,
                true,
            )
            .await
            .map(drop)
        {
            Ok(()) => {}
            Err(mut err) => {
                let mut rail = self.shared.rail();
                let mut runs = self.shared.runs();
                if runs.slot(&id).is_some_and(|slot| slot.attempt() == attempt) {
                    runs.forget(&id);
                    self.shared.events.observed.notify_waiters();
                    if rail.node(crate::rail::agent_id(&id)?)?.worktree().is_none() {
                        report_undo(
                            "remove the Agent from the Rail",
                            rail.remove(crate::rail::agent_id(&id)?),
                        );
                    } else if request.start_attribution.is_some() {
                        let path = self.project_dir().to_string_lossy().into_owned();
                        let cause = err.message.clone();
                        err.message = format!(
                            "start failed for {path} row {id}: {cause}; inspect this row before retrying"
                        );
                        err.data = Some(contracts::RpcErrorData::StartFailed {
                            path,
                            id: id.clone(),
                            cause,
                        });
                        Self::touch_creation(ctx, &id, request.start_attribution.as_ref())?;
                    }
                }
                drop((rail, runs));
                ctx.emit(EventData::RailChanged);
                return Err(err);
            }
        };
        if request.start_attribution.is_some() {
            Self::touch_creation(ctx, &id, request.start_attribution.as_ref())?;
        }
        ctx.emit(EventData::RailChanged);
        self.shared.node(&id)
    }

    /// Parse `params` and the caller into the values the new Agent starts with, or refuse before
    /// anything is written.
    pub(super) fn spawn_request(
        &self,
        ctx: &Ctx,
        mut params: SpawnParams,
    ) -> Result<SpawnRequest, RpcError> {
        let size = self.check_spawner(ctx, &mut params)?;
        if let Some(pin) = &params.pin
            && pin.chars() > contracts::agent::Pin::MAX_CHARS
        {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "the pin holds {} characters; at most {} fit",
                    pin.chars(),
                    contracts::agent::Pin::MAX_CHARS
                ),
            ));
        }
        let by_agent = ctx.actor.kind == ActorKind::Agent;
        let mode = params.role == Some(contracts::agent::SpawnRole::Mode);
        let lean = if mode {
            None
        } else {
            self.lean_of(&mut params, by_agent)?
        };
        let role = order::check_role(params.role, by_agent)?;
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
            let first = order::steer(order, spawn_prompt.as_deref());
            let pin_len = params
                .pin
                .as_ref()
                .and_then(order::pin_line)
                .map_or(0, |line| "\n\n".len() + line.len());
            if first.len() + pin_len > crate::context_fit::MAX_BODY_BYTES {
                return Err(RpcError::new(
                    code::INVALID_PARAMS,
                    format!(
                        "body must be 1 to {} bytes",
                        crate::context_fit::MAX_BODY_BYTES
                    ),
                ));
            }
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
            // MC30: an Agent runs where its Project's folder is, unless the caller says otherwise.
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

    /// A7494a: a `mode` spawn is the root Agent's own, outside any Workstream, and gives a name and
    /// a first prompt, with no order and none of a lean child's choices.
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

    /// A7494a: the nested Mode's row, saved with its first prompt, not yet running; A28 marks a given name.
    fn insert_nested_mode(&self, ctx: &Ctx, request: &SpawnRequest) -> Result<RailNode, RpcError> {
        let mut rail = self.shared.rail();
        let id = self.insert_node(&mut rail, request)?.base.id;
        if request.given.is_some() {
            rail.set_user_named(crate::rail::agent_id(&id)?)?;
        }
        drop(rail);
        ctx.emit(EventData::RailChanged);
        self.shared.node(&id)
    }

    /// Who may start what: start attribution and internal children, and an Agent's child sits
    /// under it (F3, A26).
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
        models::check_permissions(&ctx.actor, params.permission_mode)?;
        if let Some(settings) = &params.launch.settings {
            // ST4: the Daemon refuses any caller but the user and the program before this; an
            // Agent never sends them.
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

    /// SD1: the caller's own worktree, else the folder the child starts in.
    fn dirs_home(&self, ctx: &Ctx, cwd: &str) -> PathBuf {
        let worktree = (ctx.actor.kind == ActorKind::Agent)
            .then(|| self.shared.node(&ctx.actor.id).ok())
            .flatten()
            .and_then(|node| node.worktree());
        PathBuf::from(worktree.map_or_else(|| cwd.to_owned(), |worktree| worktree.path))
    }

    /// LC4, LC7: only an Agent's own start is lean, so only it names a scout or extras.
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

    /// Write the Agent node of `request`.
    fn insert_node(
        &self,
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
            // A7494a: a Mode is told by its saved prompt, so no role is stored for it.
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
            Launcher::save_lean(&self.dir, &node.id, lean)?;
        }
        if let Some(settings) = &request.start_settings {
            Launcher::save_start_settings(&self.dir, &node.id, settings)?;
        }
        if !request.extra_dirs.is_empty() {
            Launcher::save_extra_dirs(&self.dir, &node.id, &request.extra_dirs)?;
        }
        if let Some(before) = &request.before {
            rail.take_place(
                crate::rail::agent_id(&node.id)?,
                crate::rail::agent_id(before)?,
            )?;
        }
        Ok(node)
    }

    /// Write the Agent node and mark its first attempt starting: one insert, so a failed write
    /// leaves no node.
    pub(super) fn insert_spawned(
        &self,
        request: &SpawnRequest,
    ) -> Result<(String, Ordinal), RpcError> {
        let mut rail = self.shared.rail();
        let node = self.insert_node(&mut rail, request)?;
        let attempt = rail.allocate_attempt(crate::rail::agent_id(&node.id)?)?;
        self.shared.mark_starting(&node.id, attempt.clone());
        if request.by_user_named {
            rail.set_user_named(crate::rail::agent_id(&node.id)?)?;
        }
        if let Some(slot) = self.shared.runs().slot_mut(&node.id) {
            slot.request_start(request.settle_name, request.branch.as_deref());
        }
        Ok((node.base.id, attempt))
    }

    /// X11: start `command` in a Terminal owned by Agent `params.id`; it adds no Rail node.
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
            let rail = self.shared.rail();
            let node = rail.node(crate::rail::agent_id(&id)?)?;
            let saved_cwd = match self.shared.runs().slot(&id) {
                Some(Slot::Running(run)) => Some(run.cwd().to_owned()),
                _ => None,
            };
            (node, saved_cwd)
        };
        if node.kind() != NodeKind::Agent {
            return Err(RpcError::new(
                code::INVALID_PARAMS,
                format!("{id} is not an Agent"),
            ));
        }
        self.shared.guard_reach(&ctx.actor, &id, true)?;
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

    /// X12: start the user's login shell in the owner's folder (LH25), owned by any Agent or the Project.
    pub(super) async fn open_terminal(&self, params: OpenParams) -> Result<Opened, RpcError> {
        let OpenParams {
            workstream,
            cols,
            rows,
        } = params;
        let size = self.terminal_size(cols, rows)?;
        let (owner, cwd) = match workstream {
            Some(workstream) => {
                self.shared
                    .rail()
                    .node(crate::rail::agent_id(&workstream)?)?;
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
            .spawn_shell_owned(&cwd, &shell, &owner, BTreeMap::new(), size)
            .await?;
        Ok(Opened {
            terminal_id: spawned.id,
        })
    }

    /// OA4: the Adapter node `id`'s Engine names.
    fn adapter_of(&self, id: &str) -> Result<models::Adapter, RpcError> {
        let node = self.shared.rail().node(crate::rail::agent_id(id)?)?;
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
        // O2, O3: the first Steer is the node's order, whichever way it was set.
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

    /// Start Claude Code for node `id`, marked as starting, in a Terminal recorded in the Rail,
    /// then register and watch it; returns the Terminal's id. Failed cleanup keeps its Worktree
    /// ownership record so reopening can recover it without deleting unrelated work.
    pub(super) async fn run_agent(
        &self,
        launch: Launch<'_>,
        first: Option<String>,
        startup_context: bool,
    ) -> Result<String, RpcError> {
        let (id, attempt, cwd) = (launch.id, launch.attempt, launch.cwd);
        let adapter = self.adapter_of(id)?;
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

    /// Start `command` (the login shell when `None`) in a Terminal and, when `attach` is `Now`,
    /// record it as the one behind node `id`.
    pub(super) async fn spawn_behind(
        &self,
        id: &str,
        spawn: TerminalSpawn,
        attach: Attach,
    ) -> Result<terminal::Spawned, RpcError> {
        // MC52: the core's list names this Terminal's Project, Agent and Attempt.
        let attempt = self
            .shared
            .rail()
            .node(crate::rail::agent_id(id)?)?
            .attempt()
            .map(|attempt| attempt.to_string())
            .unwrap_or_default();
        let socket = rpc::socket_path().ok();
        let labels = terminal::reconcile::labels(
            &self.project_dir().to_string_lossy(),
            id,
            &attempt,
            socket.as_deref(),
        );
        let spawned = self.shared.terminals.spawn_labelled(spawn, labels).await?;
        if attach == Attach::Now {
            let attached = self
                .shared
                .rail()
                .attach_terminal(crate::rail::agent_id(id)?, &spawned.id);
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
    /// Controlled launch completion at the production lifecycle seam, without a vendor or PTY.
    pub fn start_for_test(&self, id: &str, first: Option<String>) -> Result<(), RpcError> {
        self.start_in_terminal_for_test(id, "fixture", None, first)
    }

    /// AY12: controlled launch completion attached to `terminal_id` on `engine`, without a PTY.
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

    /// Isolate the vendor socket in a process-free Daemon observer.
    pub fn with_launcher_for_test(mut self, launcher: Launcher) -> Self {
        self.launcher = launcher;
        self
    }
}

#[cfg(test)]
#[allow(clippy::too_many_lines)]
mod idle_tests {
    use super::*;

    #[tokio::test(start_paused = true)]
    async fn a5556c_start_paths_require_explicit_input() {
        for (kind, parent, restart) in [
            (NodeKind::Workstream, false, false),
            (NodeKind::Agent, false, false),
            (NodeKind::Agent, true, false),
            (NodeKind::Workstream, false, true),
            (NodeKind::Agent, false, true),
        ] {
            let (_dir, _bus, shared) = tests::shared_over_temp_dir(Arc::new(|| 0));
            let mut rail = shared.rail();
            let home = rail
                .insert(NodeKind::Workstream, "Home", None, None)
                .unwrap();
            let node = rail
                .insert_ordered(
                    kind,
                    "Waiting",
                    parent.then_some(home.id.as_str()),
                    None,
                    restart.then_some(&Order::work("stored order")),
                    None,
                )
                .unwrap();
            if restart {
                let mut earlier = Run::starting(
                    models::Adapter::ClaudeCode,
                    Arc::new(|| 0),
                    contracts::agent::Ordinal::parse("1").unwrap(),
                    "old".into(),
                    "/".into(),
                    None,
                    true,
                    false,
                );
                shared.apply(Some(&mut rail), &mut earlier, &mut Facts::default(), &node.id, &Actor::user(),
                    Observation::Signal(serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"earlier request"})), None).unwrap();
                assert!(earlier.input_started());
                shared.runs().put(&node.id, Slot::Running(earlier));
            }
            let prompt = order::first_input(
                None,
                node.work().as_ref(),
                None,
                None,
                rail.order_revision(crate::rail::agent_id(&node.id).unwrap())
                    .unwrap()
                    .is_some(),
                if restart { "2" } else { "1" },
            );
            let mut run = Run::starting(
                models::Adapter::ClaudeCode,
                Arc::new(|| 0),
                contracts::agent::Ordinal::parse("1").unwrap(),
                "none".into(),
                "/".into(),
                prompt,
                true,
                false,
            );
            for observation in [
                Observation::Signal(serde_json::json!({"hook_event_name":"SessionStart"})),
                Observation::Title("✳ ready".into()),
                Observation::Tick,
                Observation::Signal(serde_json::json!({"hook_event_name":"Stop"})),
                Observation::Tick,
            ] {
                let (input, _) = shared
                    .apply(
                        Some(&mut rail),
                        &mut run,
                        &mut Facts::default(),
                        &node.id,
                        &Actor::daemon(),
                        observation,
                        None,
                    )
                    .unwrap();
                assert!(input.is_none(), "automatic startup input: {input:?}");
                assert!(!run.input_started());
                assert!(run.steer().is_none());
            }
            shared.apply(Some(&mut rail), &mut run, &mut Facts::default(), &node.id, &Actor::user(),
                Observation::Signal(serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"my request"})), None).unwrap();
            assert!(run.input_started());
        }
        // Resume uses its actual promotion seam: a retained order is not fresh input.
        let (_dir, _bus, shared) = tests::shared_over_temp_dir(Arc::new(|| 0));
        let mut rail = shared.rail();
        let node = rail
            .insert_ordered(
                NodeKind::Agent,
                "Resumed",
                None,
                None,
                Some(&Order::work("retained")),
                None,
            )
            .unwrap();
        let mut earlier = Run::starting(
            models::Adapter::ClaudeCode,
            Arc::new(|| 0),
            contracts::agent::Ordinal::parse("1").unwrap(),
            "old".into(),
            "/".into(),
            None,
            true,
            false,
        );
        shared.apply(Some(&mut rail), &mut earlier, &mut Facts::default(), &node.id, &Actor::user(),
            Observation::Signal(serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"earlier request"})), None).unwrap();
        assert!(earlier.input_started());
        shared.runs().put(&node.id, Slot::Running(earlier));
        let (done, _completion) = oneshot::channel();
        let conversation = "00000000-0000-4000-8000-000000000001";
        let mut runs = HashMap::from([(
            crate::id::AgentId::parse(&node.id).unwrap(),
            Agent {
                facts: Facts::default(),
                slot: Slot::Resuming {
                    mode: contracts::agent::ResumeMode::default(),
                    attempt: contracts::agent::Ordinal::parse("2").unwrap(),
                    since: 0,
                    old: None,
                    conversation_id: conversation.into(),
                    fork: false,
                    cwd: "/".into(),
                    prompt: None,
                    starred: true,
                    terminal_id: Some("fixture".into()),
                    parked: VecDeque::new(),
                    done,
                },
            },
        )]);
        let (input, _) = shared.finish_resuming(Some(&mut rail), &mut runs, &node.id, Actor::daemon(),
            serde_json::json!({"hook_event_name":"SessionStart","source":"resume","session_id":conversation})).unwrap();
        assert!(input.is_none());
        let Some(Agent {
            slot: Slot::Running(run),
            facts,
        }) = runs.agent_mut(&node.id)
        else {
            panic!("resume was not promoted")
        };
        assert!(!run.input_started());
        shared
            .apply(
                Some(&mut rail),
                run,
                facts,
                &node.id,
                &Actor::user(),
                Observation::Signal(
                    serde_json::json!({"hook_event_name":"UserPromptSubmit","prompt":"continue"}),
                ),
                None,
            )
            .unwrap();
        assert!(run.input_started());
        let work = Order::work("build");
        assert_eq!(
            order::first_input(None, Some(&work), Some("details"), None, true, "1"),
            Some("build\n\nDetails:\ndetails".into())
        );
        for words in ["saved opening", "new Ask", "creation prompt"] {
            assert_eq!(
                order::first_input(Some(words.into()), None, None, None, false, "1"),
                Some(words.into())
            );
        }
    }
}
