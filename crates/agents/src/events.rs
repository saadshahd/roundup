#![deny(clippy::too_many_lines)]

use super::*;
use crate::agent::{self, fold};
use crate::core::here;
use crate::tool_git::ToolGit;

impl Observation {
    fn name(&self) -> &str {
        match self {
            Self::Signal(payload) => crate::hooks::see(payload).name,
            Self::Title(_) => "title",
            Self::Tick => "tick",
            Self::Processes { .. } => "processes",
            Self::Stopped => "stop",
            Self::Exit { .. } => "exit",
            Self::Program { .. } => "program status",
            Self::Finished(_) => "finished",
            Self::Failed(_) => "failed",
            Self::Resumed(_) => "resumed",
            Self::Restored(_) => "restored",
            Self::Judged { .. } => "stop judged",
            Self::Delivered => "message delivery",
            Self::Silent => "silent",
            Self::Screen(_) => "screen",
            Self::ScreenAsked { .. } | Self::Output => "screen asked",
            Self::Interrupted | Self::QuietPrompt => "interrupt",
            Self::Commands(_) => "commands",
            Self::Order(_) => "order",
            Self::Declared(_) => "declared weight",
        }
    }
}

pub(super) struct State {
    pub(super) later: Later,
    pub(super) observed: Arc<tokio::sync::Notify>,
    pub(super) foreign_starts: Mutex<std::collections::HashSet<String>>,
    pub(super) table_reads: Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
    pub(super) retry_ends: Mutex<HashMap<String, String>>,
    pub(super) channel_deadline: Duration,
    pub(super) inbox: Arc<InboxState>,
    pub(super) stall: std::sync::OnceLock<crate::StallObserver>,
    pub(super) stop_model: Arc<dyn crate::StopModel>,
    pub(super) servers: crate::servers::Servers,
}

impl State {
    pub(super) fn new(channel_deadline: Duration, stop_model: Arc<dyn crate::StopModel>) -> Self {
        Self {
            later: Default::default(),
            observed: Default::default(),
            foreign_starts: Default::default(),
            table_reads: Default::default(),
            retry_ends: Default::default(),
            channel_deadline,
            inbox: Default::default(),
            stall: Default::default(),
            stop_model,
            servers: Default::default(),
        }
    }
}

impl Drop for State {
    fn drop(&mut self) {
        self.observed.notify_waiters();
    }
}

impl Shared {
    pub(super) async fn follow_transcript(self: &Arc<Self>, id: &str, payload: &serde_json::Value) {
        let owner = id.to_owned();
        let accepted = self
            .on_state(here!(), move |state| {
                state
                    .runs()
                    .slot(&owner)
                    .is_some_and(|slot| !matches!(slot, Slot::Gone))
            })
            .await;
        if accepted {
            let me = self.me.clone();
            self.events.inbox.grown.get_or_init(|| {
                Arc::new(move |agent, path| {
                    if let Some(shared) = me.upgrade() {
                        shared.publish_printed(agent, path);
                    }
                })
            });
            self.events.inbox.scan(id, payload);
            self.read_servers(id, payload);
        }
    }

    pub(crate) fn at_empty_prompt(&self, terminal: &str) -> bool {
        self.terminals
            .read_screen(terminal, None)
            .is_ok_and(|screen| {
                crate::jobs::prompt_row_empty(&screen.lines)
                    && crate::claude_code::starting::pre_session_question(&screen.lines).is_none()
            })
    }

    pub(super) fn observe_program(
        &self,
        terminal: &str,
        status: Status,
        blocked: Option<terminal::BlockedKind>,
    ) {
        let found = self.runs().iter().find_map(|(id, agent)| {
            let Slot::Running(run) = &agent.slot else {
                return None;
            };
            let view = run.view();
            (run.terminal_id() == terminal
                && !run.ended()
                && view.status_source.reads_program()
                && (view.status_source != crate::StatusSource::HooksUntilPrompt
                    || self.at_empty_prompt(terminal)))
            .then(|| (id.to_string(), run.attempt().to_string(), view.next_due))
        });
        if let Some((id, attempt, before_due)) = found
            && let Ok(after_due) = self.observe(
                Actor::daemon(),
                &id,
                &attempt,
                Observation::Program { status, blocked },
            )
            && after_due != before_due
        {
            self.table_read_of(&id).notify_one();
        }
    }

    pub(super) async fn channel_up(
        self: &Arc<Self>,
        actor: &Actor,
        id: &str,
    ) -> Result<(), RpcError> {
        let (actor, id) = (actor.clone(), id.to_owned());
        self.on_state(here!(), move |state| {
            state.rail().node(crate::rail::agent_id(&id)?)?;
            if actor.kind != ActorKind::Agent || actor.id != id {
                return Err(RpcError::forbidden(format!(
                    "only {} may report its Channel",
                    state.rail().name_or_gone(&id)?
                )));
            }
            let attempt = state.runs().slot(&id).map(|slot| slot.attempt().to_owned());
            if let Some(attempt) = attempt {
                state
                    .shared()
                    .set_channel(actor, &id, &attempt, Channel::Up);
            }
            Ok(())
        })
        .await
    }

    pub(crate) fn awaiting_channel(&self, id: &str) -> bool {
        let mcp = self
            .rail()
            .get_mcp()
            .is_ok_and(|mcp| crate::models::mcp_on(self.mcp_env.as_deref(), mcp.on));
        mcp && self.is_door(id) && channel_in(self.runs().agent(id)) == Some(Channel::Pending)
    }

    pub(super) fn set_channel(&self, by: Actor, id: &str, attempt: &str, channel: Channel) {
        let changed = {
            let mut runs = self.runs();
            let agent = runs
                .agent_mut(id)
                .filter(|agent| agent.slot.attempt() == attempt);
            let current = channel_in(agent.as_deref());
            let moves = match (current, channel) {
                (None, _) | (Some(Channel::Up), _) => false,
                (Some(now), next) => now != next,
            };
            if let (true, Some(agent)) = (moves, agent) {
                agent.facts.channel = Some((attempt.to_owned(), channel));
            }
            moves
        };
        if changed {
            self.events.observed.notify_waiters();
            if let Err(error) = self.save_channel(id, attempt, channel) {
                log::warn!("agents: could not save {id}'s Channel: {error}");
            }
            self.announce(
                by,
                EventData::AgentChannel(ChannelEvent {
                    id: id.to_owned(),
                    channel,
                }),
            );
        }
    }

    pub(super) fn watch_channel(self: &Arc<Self>, id: &str, attempt: &str) {
        let (shared, id, attempt) = (Arc::clone(self), id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(shared.events.channel_deadline).await;
            shared.set_channel(Actor::daemon(), &id, &attempt, Channel::Missing);
        });
    }

    pub(super) fn watch_spawned(self: &Arc<Self>, id: &str, attempt: &str, agy: Option<&str>) {
        self.watch_channel(id, attempt);
        if let Some(terminal) = agy {
            self.watch_refused_model(terminal);
        }
    }

    fn watch_refused_model(self: &Arc<Self>, terminal: &str) {
        let (shared, terminal) = (Arc::clone(self), terminal.to_owned());
        tokio::spawn(async move {
            let mut every = tokio::time::interval(REFUSED_MODEL_WATCH_EVERY);
            every.tick().await;
            for _ in 0..REFUSED_MODEL_WATCH_TICKS {
                every.tick().await;
                let Ok(screen) = shared.terminals.read_screen(&terminal, None) else {
                    return;
                };
                if let Some(id) = crate::agy::refused_id(&screen.lines) {
                    crate::agy::refuse(&id);
                    return;
                }
            }
        });
    }

    fn fail_conversation_save(
        &self,
        actor: &Actor,
        id: &str,
        run: &mut Run,
        err: RpcError,
    ) -> RpcError {
        self.events.observed.notify_waiters();
        if let (Some(status), _) = run.observe(Observation::Failed(format!(
            "cannot save conversation: {err}"
        ))) {
            match run.status_event(id, status) {
                Ok(event) => self.announce(actor.clone(), event),
                Err(err) => log::warn!("agents: could not announce {id}'s failed save: {err}"),
            }
        }
        self.spawn_kill(run.terminal_id().to_owned());
        err
    }

    pub(super) fn observe(
        &self,
        actor: Actor,
        id: &str,
        attempt: &str,
        observation: Observation,
    ) -> Result<Option<i64>, RpcError> {
        let tool_git = match &observation {
            Observation::Signal(payload) => self.read_tool_git(id, payload),
            _ => ToolGit::default(),
        };
        self.observe_read(actor, id, attempt, observation, tool_git)
    }

    pub(super) async fn observe_in_lane(
        self: &Arc<Self>,
        actor: Actor,
        id: &str,
        attempt: &str,
        observation: Observation,
    ) -> Result<Option<i64>, RpcError> {
        self.signals
            .run(id, async {
                self.observe_on_core(actor, id, attempt, observation).await
            })
            .await
    }

    pub(crate) fn observe_read(
        &self,
        actor: Actor,
        id: &str,
        attempt: &str,
        observation: Observation,
        mut tool_git: ToolGit,
    ) -> Result<Option<i64>, RpcError> {
        crate::core::State::of(self).keep_writes(id, &mut tool_git);
        let observed = self.observe_locked(actor, id, attempt, observation, tool_git);
        crate::core::State::of(self).keep_facts(id);
        observed
    }

    fn observe_locked(
        &self,
        actor: Actor,
        id: &str,
        attempt: &str,
        observation: Observation,
        tool_git: ToolGit,
    ) -> Result<Option<i64>, RpcError> {
        let name = self.rail().name_or_gone(id)?;
        let first_prompt = fold::first_prompt(&observation);
        let agy_signal =
            matches!(&observation, Observation::Signal(payload) if crate::core::State::of(self).hooks_wake(id, payload))
                .then(|| actor.clone());
        let _after = AfterGuards(self);
        let mut rail = Some(self.rail());
        let (prompt, tick_at) = {
            let mut runs = self.runs();
            if runs.slot(id).is_some_and(|slot| slot.attempt() != attempt) {
                if fold::Facts::of(&observation).session_start {
                    self.events
                        .foreign_starts
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .insert(id.to_owned());
                }
                log::warn!(
                    "agents: {id}: ignored {} from earlier Attempt {attempt}",
                    observation.name()
                );
                Self::keep_shell_read(&mut runs, id, tool_git);
                return Ok(None);
            }
            if runs.slot(id).is_some_and(Slot::closing) {
                Self::keep_shell_read(&mut runs, id, tool_git);
                return Err(RpcError::conflict(format!("{name} is stopping")));
            }
            match runs
                .agent_mut(id)
                .map(|agent| (&mut agent.slot, &mut agent.facts))
            {
                Some((Slot::Running(run), agent_facts)) => {
                    if run.ended() {
                        Self::own_shell_call(agent_facts, tool_git.shell);
                        return poll::ended_run_answer(&name, &observation);
                    }
                    if let Observation::Signal(payload) = &observation
                        && let Some(rail) = rail.as_deref_mut()
                        && let Err(err) = save_signal_conversation(rail, run, id, payload)
                    {
                        return Err(self.fail_conversation_save(&actor, id, run, err));
                    }
                    self.apply_with(
                        rail.as_deref_mut(),
                        run,
                        agent_facts,
                        id,
                        &actor,
                        observation,
                        first_prompt,
                        tool_git,
                    )?
                }
                Some((Slot::Starting { parked, .. }, agent_facts)) => {
                    let Observation::Signal(payload) = observation else {
                        return Err(RpcError::not_found(&name));
                    };
                    Self::own_shell_call(agent_facts, tool_git.shell);
                    hold(id, parked, actor, payload);
                    return Ok(None);
                }
                Some((Slot::Resuming { starred, .. }, agent_facts)) => {
                    if let Observation::Title(title) = &observation {
                        *starred |= title.starts_with('✳');
                        return Ok(None);
                    }
                    let Observation::Signal(payload) = observation else {
                        return Err(RpcError::not_found(&name));
                    };
                    Self::own_shell_call(agent_facts, tool_git.shell);
                    self.finish_resuming(rail.as_deref_mut(), &mut runs, id, actor, payload)?
                }
                None => return Err(RpcError::not_found(&name)),
                Some((Slot::Gone, _)) => {
                    Self::keep_shell_read(&mut runs, id, tool_git);
                    return Err(RpcError::not_found(&name));
                }
                Some((Slot::Closing | Slot::ResumeCleanup { .. }, _)) => {
                    Self::keep_shell_read(&mut runs, id, tool_git);
                    return Err(RpcError::conflict(format!("{name} is stopping")));
                }
            }
        };
        drop(rail);
        if let Some(actor) = agy_signal {
            self.set_channel(actor, id, attempt, Channel::Up);
        }
        if let Some(prompt) = prompt {
            self.steer_first_prompt(id, attempt, prompt);
        }
        Ok(tick_at)
    }

    #[allow(clippy::too_many_arguments)]
    pub(super) fn apply(
        &self,
        rail: Option<&mut rail::Rail>,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        observation: Observation,
        first_prompt: Option<Option<String>>,
    ) -> Result<Applied, RpcError> {
        self.apply_with(
            rail,
            run,
            agent_facts,
            id,
            actor,
            observation,
            first_prompt,
            ToolGit::default(),
        )
    }

    #[allow(clippy::too_many_arguments)]
    fn apply_with(
        &self,
        rail: Option<&mut rail::Rail>,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        observation: Observation,
        first_prompt: Option<Option<String>>,
        tool_git: ToolGit,
    ) -> Result<Applied, RpcError> {
        let mut later = Vec::new();
        let waits = run.view().waits.clone();
        let applied = self.fold_into(
            rail,
            run,
            agent_facts,
            id,
            actor,
            observation,
            first_prompt,
            tool_git,
            &mut later,
        );
        self.events.later.push(later);
        if run.view().waits != waits {
            self.announce(Actor::daemon(), EventData::RailChanged);
        }
        applied
    }

    #[allow(clippy::too_many_arguments)]
    fn fold_into(
        &self,
        mut rail: Option<&mut rail::Rail>,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        observation: Observation,
        first_prompt: Option<Option<String>>,
        tool_git: ToolGit,
        later: &mut Vec<Job>,
    ) -> Result<Applied, RpcError> {
        self.events.observed.notify_waiters();
        let facts = fold::Facts::of(&observation);
        if facts.session_start {
            run.note_session_start();
        }
        if facts.star {
            run.note_star();
        }
        if facts.prompt {
            run.note_prompt_seen();
            agent_facts
                .preface
                .take_if(|preface| *preface == agent::Preface::Slept);
        }
        if facts.starts_input(run) {
            let (id, attempt) = (id.to_owned(), run.attempt().to_owned());
            later.push(Box::new(move |shared| {
                shared.save_input_started(&id, &attempt)
            }));
            run.start_input();
        }
        if let Observation::Signal(payload) = &observation {
            self.announce_tool_call(agent_facts, actor, id, run.cwd(), payload, tool_git);
            later.extend(self.advise_permission(&mut agent_facts.prompts, id, payload));
        }
        let before_compactions = run.view().compactions;
        let before_quiet = (!run.ended()).then(|| run.view().quiet_since).flatten();
        if facts.prompt
            && let Some(rail) = rail.as_deref_mut()
        {
            self.note_started_turn(rail, run, id);
        }
        let now = (self.clock)();
        let mut failed = None;
        for effect in fold::decide(run, id, observation, &facts, now, first_prompt) {
            if let Err(err) = self.perform(
                rail.as_deref_mut(),
                run,
                agent_facts,
                id,
                actor,
                effect,
                later,
            ) {
                failed.get_or_insert(err);
            }
        }
        if run.view().compactions != before_compactions {
            self.rail_view
                .compactions_rev
                .fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        let after_quiet = (!run.ended()).then(|| run.view().quiet_since).flatten();
        if after_quiet != before_quiet {
            self.rail_view.set_quiet(id, after_quiet);
        }
        if let Some(err) = failed {
            if let Some(prompt) = run.release_prompt() {
                let (id, attempt) = (id.to_owned(), run.attempt().to_owned());
                later.push(Box::new(move |shared| {
                    shared.steer_first_prompt(&id, &attempt, prompt);
                    Ok(())
                }));
            }
            return Err(err);
        }
        let prompt = run.release_prompt();
        Ok((prompt, run.view().next_due))
    }

    fn announce_tool_call(
        &self,
        agent_facts: &mut agent::Facts,
        actor: &Actor,
        id: &str,
        cwd: &str,
        payload: &serde_json::Value,
        tool_git: ToolGit,
    ) {
        if let Some((top, head)) = tool_git.start {
            agent_facts.start_at(top, head);
        }
        for path in crate::hooks::writes(payload).paths {
            agent_facts.record(path);
        }
        Self::own_shell_call(agent_facts, tool_git.shell);
        if let Some(call) = claude_code::toolcall::fold_call(
            &mut agent_facts.tool_call,
            payload,
            cwd,
            (self.clock)(),
        ) {
            if claude_code::toolcall::changes_checkout(&call.tool) {
                self.git.note_tool_call(id);
            }
            if claude_code::toolcall::ran_gh(&call) {
                self.worktree_holds.ask(id);
            }
            self.announce(
                actor.clone(),
                EventData::AgentToolCall(Box::new(contracts::agent::ToolCallEvent {
                    id: id.to_owned(),
                    call,
                })),
            );
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn perform(
        &self,
        rail: Option<&mut rail::Rail>,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        effect: fold::Effect,
        later: &mut Vec<Job>,
    ) -> Result<(), RpcError> {
        use fold::Effect;
        match effect {
            Effect::SubmitSteer => {
                let written = match run.steer().and_then(|steer| steer.slash_written.as_ref()) {
                    None => true,
                    Some(gate) => slash_gate(gate)?,
                };
                if written {
                    run.submit_steer();
                }
            }
            Effect::AckLaunchPrompt => self.ack_launch_prompt(rail, run, id)?,
            Effect::UserSubmitted => self.terminals.submitted(run.terminal_id()),
            Effect::ShowOnRail => {
                if let Some(rail) = rail
                    && rail.set_visibility(
                        crate::rail::agent_id(id)?,
                        contracts::agent::RailVisibility::Shown,
                    )?
                {
                    self.announce(actor.clone(), EventData::RailChanged);
                }
            }
            Effect::RailChanged => self.announce(actor.clone(), EventData::RailChanged),
            Effect::Completed(completion) => {
                self.announce(actor.clone(), EventData::AgentCompleted(completion))
            }
            Effect::SettleSteer => {
                let written = match run.steer().and_then(|steer| steer.slash_written.as_ref()) {
                    None => false,
                    Some(gate) => slash_gate(gate)?,
                };
                if written && let Some(steer) = run.take_steer() {
                    let _ = steer.submitted.send(());
                }
            }
            Effect::AckInterrupt(late_prompt) => {
                let acked = run.take_interrupt().map(|w| w.send(())).is_some();
                if acked || late_prompt {
                    claude_code::toolcall::interrupt(&mut agent_facts.tool_call, (self.clock)());
                }
            }
            Effect::Exit => {
                run.exit();
                if let Some(rail) = rail {
                    let agent = crate::rail::agent_id(id)?;
                    rail.detach_terminal(agent)?;
                    if let Some(end) = run.kept_end() {
                        rail.record_run_end(agent, &end)?;
                    }
                    if !run.closing() && run.asleep().is_none() {
                        self.spawn_close_owned(id);
                        if let Some(worktree) = rail.worktree_of(&rail.node(agent)?)? {
                            self.spawn_release_ended(id, worktree);
                        }
                    }
                    self.spawn_sweep();
                }
            }
            Effect::SaveBackground(background) => {
                let (id, attempt) = (id.to_owned(), run.attempt().to_owned());
                later.push(Box::new(move |shared| {
                    shared.save_background(&id, &attempt, background)
                }));
            }
            Effect::SaveFinished(finished) => {
                if let Some(rail) = rail
                    && let Some(id) = crate::id::AgentId::parse(id)
                {
                    rail.set_finished(id, finished)?;
                    run.note_finished_saved(finished);
                }
            }
            Effect::Publish(status) => {
                let (owned, attempt, kept) =
                    (id.to_owned(), run.attempt().to_owned(), status.clone());
                later.push(Box::new(move |shared| {
                    if let Err(err) = shared.save_status(&owned, &attempt, &kept) {
                        log::warn!("agents: could not keep {owned}'s Status: {err}");
                    }
                    Ok(())
                }));
                self.announce_status(run, agent_facts, id, actor, status)?;
            }
            Effect::Name(name) => {
                if let Some(rail) = rail {
                    self.name_from_prompt(rail, run, id, actor, name)?;
                }
            }
            Effect::Title => {
                if let Some(rail) = rail {
                    self.name_from_title(rail, run, id, actor, later)?;
                }
            }
            Effect::Judge(stop) => {
                self.judge_stop(id, run.attempt(), &stop, agent_facts.tool_call.as_ref())
            }
        }
        Ok(())
    }

    pub(super) fn publish_status(
        &self,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        status: Status,
    ) -> Result<(), RpcError> {
        if let Err(err) = self.save_status(id, run.attempt(), &status) {
            log::warn!("agents: could not keep {id}'s Status: {err}");
        }
        self.announce_status(run, agent_facts, id, actor, status)
    }

    fn announce_status(
        &self,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        status: Status,
    ) -> Result<(), RpcError> {
        let resume_moved = resume_wait::fold(&mut agent_facts.resume, &status, (self.clock)());
        let status =
            crate::shown_status::shown_status(&status, agent_facts.wait, agent_facts.ask.as_ref());
        let status = resume_wait::resuming(&status, agent_facts.resume.as_ref());
        self.announce(actor.clone(), run.status_event(id, status)?);
        if resume_moved {
            self.announce(Actor::daemon(), EventData::RailChanged);
        }
        Ok(())
    }

    fn name_from_title(
        &self,
        rail: &mut rail::Rail,
        run: &mut Run,
        id: &str,
        actor: &Actor,
        later: &mut Vec<Job>,
    ) -> Result<(), RpcError> {
        if !self.wiring.naming()?.automatic_renaming
            || rail.user_named(crate::rail::agent_id(id)?)?
        {
            run.set_title_pending(false);
            return Ok(());
        }
        let Some((conversation, cwd)) = rail.conversation(crate::rail::agent_id(id)?)? else {
            return Ok(());
        };
        let (id, attempt, actor) = (id.to_owned(), run.attempt().to_owned(), actor.clone());
        later.push(Box::new(move |shared| {
            let launcher = &shared.rail_view.launcher;
            let Some(title) = launcher.first_title(std::path::Path::new(&cwd), &conversation)
            else {
                return Ok(());
            };
            let mut rail = shared.rail();
            let mut runs = shared.runs();
            let Some(Agent {
                slot: Slot::Running(run),
                ..
            }) = runs.agent_mut(&id)
            else {
                return Ok(());
            };
            if run.attempt() != attempt || !run.title_pending() {
                return Ok(());
            }
            run.set_title_pending(false);
            if let Some(name) = name::from_title(&title) {
                shared.rename_automatically(&mut rail, &id, &actor, name)?;
            }
            Ok(())
        }));
        Ok(())
    }

    fn rename_automatically(
        &self,
        rail: &mut rail::Rail,
        id: &str,
        actor: &Actor,
        name: String,
    ) -> Result<(), RpcError> {
        let parent = rail.node(crate::rail::agent_id(id)?)?.base.parent;
        let siblings = rail.tree()?;
        let taken = siblings
            .iter()
            .filter(|node| node.id != id && node.parent == parent)
            .map(|node| node.name.as_str());
        let before = rail.node(crate::rail::agent_id(id)?)?.base.name;
        let node = rail.rename(crate::rail::agent_id(id)?, &name::unique(&name, taken))?;
        if node.name != before {
            self.announce(
                actor.clone(),
                EventData::RailRenamed {
                    id: node.base.id,
                    name: node.base.name,
                },
            );
        }
        self.announce(actor.clone(), EventData::RailChanged);
        Ok(())
    }

    fn name_from_prompt(
        &self,
        rail: &mut rail::Rail,
        run: &mut Run,
        id: &str,
        actor: &Actor,
        name: Option<String>,
    ) -> Result<(), RpcError> {
        if run.claim_name()
            && self.wiring.naming()?.automatic_renaming
            && let node = rail.node(crate::rail::agent_id(id)?)?
            && (node.kind() == NodeKind::Agent
                || (node.kind() == NodeKind::Workstream
                    && name::is_workstream_placeholder(&node.name)))
            && !rail.user_named(crate::rail::agent_id(id)?)?
        {
            run.set_title_pending(true);
            if let Some(name) = name {
                self.rename_automatically(rail, id, actor, name)?;
            }
        }
        Ok(())
    }
}

pub(super) fn channel_in(agent: Option<&Agent>) -> Option<Channel> {
    let Agent { slot, facts } = agent?;
    let live = match slot {
        Slot::Running(run) => !run.ended() && !run.closing(),
        Slot::Starting { .. } | Slot::Resuming { .. } => true,
        Slot::Closing | Slot::ResumeCleanup { .. } | Slot::Gone => false,
    };
    live.then(|| match &facts.channel {
        Some((attempt, channel)) if attempt == slot.attempt() => *channel,
        _ => Channel::Pending,
    })
}

pub(super) fn bound_from_env(name: &str, default: Duration) -> Duration {
    match std::env::var(name) {
        Ok(ms) => ms.parse().map(Duration::from_millis).unwrap_or_else(|_| {
            log::warn!("agents: {name}={ms:?} is not milliseconds; ignored");
            default
        }),
        Err(_) => default,
    }
}

pub(super) fn channel_deadline_from_env() -> Duration {
    bound_from_env("ROUNDUP_CHANNEL_DEADLINE_MS", CHANNEL_DEADLINE)
}

const REFUSED_MODEL_WATCH_EVERY: Duration = Duration::from_secs(1);
const REFUSED_MODEL_WATCH_TICKS: u32 = 60;
const START_SCREEN_READ: Duration = Duration::from_millis(500);
const SCREEN_SETTLE: Duration = Duration::from_millis(150);
const OPEN_AGENT_READ: Duration = Duration::from_secs(2);
const OPEN_COMMAND_READ: Duration = Duration::from_millis(500);

pub(super) fn interrupt_bound_from_env() -> Duration {
    bound_from_env("ROUNDUP_INTERRUPT_BOUND_MS", INTERRUPT_BOUND)
}

pub(super) async fn watch(
    shared: Arc<Shared>,
    id: String,
    attempt: Ordinal,
    mut events: Receiver<Arc<EventData>>,
) {
    let mut tick = match shared
        .poll_processes(&id, &attempt, None, Duration::ZERO)
        .await
    {
        Ok(tick_at) => tick_after(&shared, tick_at),
        Err(err) if matches!(err.code, code::NOT_FOUND | code::CONFLICT) => return,
        Err(err) => return log::warn!("agents: {REGISTERED}: {err}"),
    };
    let polled = shared.table_read_of(&id);
    let mut screen_read = tokio::time::interval(START_SCREEN_READ);
    screen_read.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut agent_read = tokio::time::interval(OPEN_AGENT_READ);
    agent_read.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut command_read = tokio::time::interval(OPEN_COMMAND_READ);
    command_read.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    let mut quiet_read = crate::screen_ask::interval();
    let mut stretch = crate::screen_ask::Stretch::default();
    let mut was_reading = true;
    loop {
        let reading = shared.start_screen(&id).is_some();
        if reading && !was_reading {
            screen_read.reset_after(SCREEN_SETTLE);
        }
        was_reading = reading;
        let open_agents = shared.open_agents(&id);
        let open_commands = shared.open_commands(&id);
        let observation = tokio::select! {
            _ = quiet_read.tick(), if shared.decide.screen_ask_wanted() => {
                shared.screen_ask_step(&id, &attempt, &mut stretch).await;
                continue;
            }
            _ = screen_read.tick(), if reading => match shared.start_screen(&id) {
                Some(lines) => Observation::Screen(lines),
                None => continue,
            },
            _ = agent_read.tick(), if !open_agents.is_empty() => {
                shared.close_ended(&id, &attempt, open_agents, crate::codex::agent_over).await;
                continue;
            }
            _ = command_read.tick(), if !open_commands.is_empty() => {
                shared.close_ended(&id, &attempt, open_commands, crate::codex::command_over).await;
                continue;
            }
            () = polled.notified() => {
                match shared.poll_processes(&id, &attempt, None, Duration::ZERO).await {
                    Ok(tick_at) => tick = tick_after(&shared, tick_at),
                    Err(err) if matches!(err.code, code::NOT_FOUND | code::CONFLICT) => return,
                    Err(err) => return log::warn!("agents: {REGISTERED}: {err}"),
                }
                continue;
            }
            event = events.recv() => match event.map(Arc::unwrap_or_clone) {
                Ok(EventData::TerminalTitle(title)) => Observation::Title(title.title),
                Ok(EventData::TerminalExited(exited)) => Observation::Exit { code: exited.code },
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            },
            () = sleep_until(tick.unwrap_or_else(Instant::now)), if tick.is_some() => Observation::Tick,
        };
        let exited = matches!(observation, Observation::Exit { .. });
        let max_age = if matches!(observation, Observation::Tick | Observation::Screen(_)) {
            ps_table::MAX_AGE
        } else {
            Duration::ZERO
        };
        let tick_at = match shared
            .observe_on_core(Actor::daemon(), &id, &attempt, observation)
            .await
        {
            Ok(tick_at) => tick_at,
            Err(err) if matches!(err.code, code::NOT_FOUND | code::CONFLICT) => return,
            Err(err) => return log::warn!("agents: {REGISTERED}: {err}"),
        };
        if exited {
            return;
        }
        let tick_at = match shared.poll_processes(&id, &attempt, tick_at, max_age).await {
            Ok(tick_at) => tick_at,
            Err(err) if matches!(err.code, code::NOT_FOUND | code::CONFLICT) => return,
            Err(err) => return log::warn!("agents: {REGISTERED}: {err}"),
        };
        tick = tick_after(&shared, tick_at);
    }
}

fn slash_gate(gate: &Mutex<bool>) -> Result<bool, RpcError> {
    gate.lock()
        .map(|written| *written)
        .map_err(|_| RpcError::internal("slash-command write gate lock is poisoned"))
}

fn tick_after(shared: &Shared, tick_at: Option<i64>) -> Option<Instant> {
    tick_at.map(|at| {
        let wait = u64::try_from(at - (shared.clock)()).unwrap_or(0);
        Instant::now() + Duration::from_millis(wait)
    })
}

#[cfg(test)]
mod a21_tests;
#[cfg(test)]
mod a7180_decide_tests;
#[cfg(test)]
pub(crate) mod a7180_tests;
#[cfg(test)]
mod ae11666_tests;
#[cfg(test)]
mod ae11804_tests;
mod inbox;
mod later;
pub use inbox::InboxObserver;
pub(crate) use inbox::InboxState;
pub(crate) use later::{AfterGuards, Job, Later};
#[cfg(test)]
mod ph12787_tests;
mod poll;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod ts23_tests;
#[cfg(test)]
mod u177_tests;

impl Agents {
    pub fn turn_identity(&self, maker: &str) -> Option<contracts::event::Completion> {
        let runs = self.shared.runs();
        let Slot::Running(run) = runs.slot(maker)? else {
            return None;
        };
        if run.ended() || run.closing() {
            return None;
        }
        Some(contracts::event::Completion {
            maker: maker.to_owned(),
            attempt: run.attempt().to_string(),
            turn: run.view().turn.as_deref()?.to_owned(),
        })
    }
}
#[cfg(test)]
mod watch_tests;
