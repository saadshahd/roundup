#![deny(clippy::too_many_lines)]

use super::*;
use crate::agent::{self, fold};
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

pub(super) type Job = Box<dyn FnOnce(&Shared) -> Result<(), RpcError> + Send>;

/// What `apply_with` leaves for after the `rail` and `runs` guards drop: one batch per Signal, in
/// the order the guards admitted them, each run in its own order and stopped at its first failure.
#[derive(Default)]
pub(super) struct Later {
    queue: Mutex<std::collections::VecDeque<Vec<Job>>>,
    turn: Mutex<()>,
    /// Owner records are read, changed and replaced whole, so two writers never interleave.
    pub(super) owners: Mutex<()>,
    #[cfg(test)]
    pub(super) owner_write: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
}

/// Runs the queued effects when the guards its holder declared after it are gone.
pub(super) struct AfterGuards<'a>(pub(super) &'a Shared);

impl Drop for AfterGuards<'_> {
    fn drop(&mut self) {
        if !std::thread::panicking() {
            self.0.run_later();
        }
    }
}

impl Shared {
    pub(super) fn run_later(&self) {
        let later = &self.events.later;
        let _turn = later.turn.lock().unwrap_or_else(|e| e.into_inner());
        loop {
            let batch = later
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .pop_front();
            let Some(batch) = batch else {
                return;
            };
            for job in batch {
                if let Err(err) = job(self) {
                    log::warn!("agents: an effect left after the guards failed: {err}");
                    break;
                }
            }
        }
    }
}

pub(super) struct State {
    pub(super) later: Later,
    /// Wake lifecycle observers even when an acknowledgement leaves Status unchanged.
    pub(super) observed: Arc<tokio::sync::Notify>,
    /// A8473e: Agents whose `SessionStart` arrived for an Attempt other than the one waiting.
    pub(super) foreign_starts: Mutex<std::collections::HashSet<String>>,
    /// DCL3: each Agent's watcher, woken when a Signal makes it read the process table.
    pub(super) table_reads: Mutex<HashMap<String, Arc<tokio::sync::Notify>>>,
    /// A8473g: the end cause of each Agent's last failed Retry, until a Retry starts.
    pub(super) retry_ends: Mutex<HashMap<String, String>>,
    /// E6: how long after a start `agent.channelUp` may take before the Channel is `missing`.
    pub(super) channel_deadline: Duration,
    /// B39: told each submitted prompt; its answer says whether the hook must drop the prompt.
    /// B50, B51: what the Claude inbox of each Agent is and what its transcript has recorded.
    pub(super) inbox: Arc<InboxState>,
    /// A7180b: the one model call that reads a Stop the rules cannot.
    pub(super) stop_model: Arc<dyn crate::StopModel>,
    /// LH1: the one model call that reads a turn's text for links, and the sets it kept (LH4).
    pub(super) links_model: Arc<dyn crate::LinksModel>,
    pub(super) links: crate::links::Links,
}

impl Drop for State {
    fn drop(&mut self) {
        // Receiver shutdown holds only the notification, so Project teardown must wake it.
        self.observed.notify_waiters();
    }
}

/// B50, B51: told the Message ids an Agent's transcript records as received from another session.
pub type InboxObserver = Arc<dyn Fn(&str, &[u32]) + Send + Sync>;

type ReadCursor = (PathBuf, Arc<Mutex<u64>>);
/// Told an Agent's id and its transcript path.
pub(super) type GrownObserver = Arc<dyn Fn(&str, &Path) + Send + Sync>;

#[derive(Default)]
pub(super) struct InboxState {
    /// B51: the latest check of each Agent's inbox, the Rail fact `inbox`.
    pub(super) facts: Mutex<HashMap<String, contracts::agent::Inbox>>,
    /// B50(c): the transcript file of each Agent and how far it has been read.
    pub(super) transcripts: Mutex<HashMap<String, ReadCursor>>,
    /// B50(c): a watch on the folder of each Agent's transcript; the file system says when the file
    /// grew, so no timer decides `delivered`.
    watches: Mutex<HashMap<String, crate::file_stream::Handle>>,
    pub(super) observer: std::sync::OnceLock<InboxObserver>,
    /// OC8788d: told an Agent's transcript path each time the watch or a Signal finds it changed.
    pub(super) grown: std::sync::OnceLock<GrownObserver>,
}

impl InboxState {
    pub(super) fn fact(&self, agent: &str) -> Option<contracts::agent::Inbox> {
        let facts = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        facts.get(agent).copied()
    }

    pub(super) fn set(&self, agent: &str, state: contracts::agent::Inbox) {
        let mut facts = self.facts.lock().unwrap_or_else(|e| e.into_inner());
        let before = facts.insert(agent.to_owned(), state);
        if state == contracts::agent::Inbox::Mismatch && before != Some(state) {
            log::warn!(
                "agents: Agent {agent}: its Claude Code speaks a messaging protocol this build does not; notes to it stay pending"
            );
        }
    }

    /// A8686d: a removed Agent's inbox record goes with its node: its fact, its transcript and the
    /// watch on the transcript's folder.
    pub(super) fn forget(&self, agent: &str) {
        let watch = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        // Dropped once the lock is free: the watch's own thread may be waiting for it.
        drop(watch);
        self.transcripts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
        self.facts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(agent);
    }

    fn cursor(&self, agent: &str) -> Option<Arc<Mutex<u64>>> {
        let files = self.transcripts.lock().unwrap_or_else(|e| e.into_inner());
        files.get(agent).map(|(_, offset)| Arc::clone(offset))
    }

    pub(super) fn read_to(&self, agent: &str) -> u64 {
        self.cursor(agent)
            .map_or(0, |at| *at.lock().unwrap_or_else(|e| e.into_inner()))
    }

    /// B50(c): scan again from `from` (`read_to` before the write), for an entry Claude Code took up
    /// before its Message was in flight; that entry follows the write.
    pub(super) fn rescan(self: &Arc<Self>, agent: &str, from: u64) {
        if let Some(at) = self.cursor(agent) {
            let mut at = at.lock().unwrap_or_else(|e| e.into_inner());
            *at = (*at).min(from);
        }
        self.scan(agent, &serde_json::Value::Null);
    }

    /// B50(c): scan again whenever the transcript at `path` changes. Claude Code records a taken-up
    /// message after the hook that follows its turn, so a Signal alone can come too early. The
    /// file is made after `SessionStart`, so the watch starts at the first scan that finds it.
    fn watch(self: &Arc<Self>, agent: &str, path: &Path) {
        let watching = self
            .watches
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .contains_key(agent);
        // Events name the real path, and a temp folder is a link on macOS.
        let Ok(file) = path.canonicalize() else {
            return;
        };
        if watching {
            return;
        }
        let (state, name) = (Arc::downgrade(self), agent.to_owned());
        let handle = crate::file_stream::shared().register(
            &file,
            crate::file_stream::Scope::File,
            move |_| {
                if let Some(state) = state.upgrade() {
                    state.scan(&name, &serde_json::Value::Null);
                }
            },
        );
        let mut watches = self.watches.lock().unwrap_or_else(|e| e.into_inner());
        watches.insert(agent.to_owned(), handle);
    }

    /// B50(c): on an Agent's Signal, tell the observer the ids its transcript newly records.
    pub(super) fn scan(self: &Arc<Self>, agent: &str, payload: &serde_json::Value) {
        self.scan_using(agent, payload, claude_code::inbox::recorded);
    }

    fn scan_using(
        self: &Arc<Self>,
        agent: &str,
        payload: &serde_json::Value,
        read: impl FnOnce(&Path, u64) -> (Vec<u32>, u64),
    ) {
        let file = {
            let mut files = self.transcripts.lock().unwrap_or_else(|e| e.into_inner());
            // Each transcript owns its I/O lock; the registry never waits for a scan.
            if let Some(path) = crate::hooks::see(payload).transcript {
                let same = files.get(agent).is_some_and(|(known, _)| *known == path);
                if !same {
                    self.watches
                        .lock()
                        .unwrap_or_else(|e| e.into_inner())
                        .remove(agent);
                    files.insert(agent.to_owned(), (path, Arc::new(Mutex::new(0))));
                }
            }
            files.get(agent).cloned()
        };
        let Some((path, offset)) = file else { return };
        let mut offset = offset.lock().unwrap_or_else(|e| e.into_inner());
        self.watch(agent, &path);
        // The report stays under the transcript's lock, so a scan that reads later ids cannot
        // report them first: receipts reach the observer, and `message.delivered` the Bus, in
        // the order Claude Code recorded them (B3563c).
        if let Some(observer) = self.observer.get() {
            let (ids, next) = read(&path, *offset);
            *offset = next;
            if !ids.is_empty() {
                observer(agent, &ids);
            }
        }
        if let Some(grown) = self.grown.get() {
            grown(agent, &path);
        }
    }
}

impl Shared {
    /// SP8684e: the transcript watch, receipt scan and link read start only for an Agent this
    /// Daemon has accepted; a Signal for any other id (another Project's, a removed Agent's)
    /// leaves no thread behind and `observe` answers it `not_found`.
    pub(super) fn follow_transcript(&self, id: &str, payload: &serde_json::Value) {
        let accepted = self
            .runs()
            .slot(id)
            .is_some_and(|slot| !matches!(slot, Slot::Gone));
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
            self.read_links(id, payload);
        }
    }

    /// TS13: whether the Terminal's screen shows Claude Code's prompt with nothing typed.
    fn at_empty_prompt(&self, terminal: &str) -> bool {
        self.terminals
            .read_screen(terminal, None)
            .is_ok_and(|screen| {
                crate::jobs::prompt_row_empty(&screen.lines)
                    && crate::claude_code::starting::pre_session_question(&screen.lines).is_none()
            })
    }

    /// PS9.2, AY7: Terminal `terminal`'s program status reaches the Agent running in it when its
    /// Adapter opts into `Observation::Program`; hooked Claude Code keeps only its Signals (PS9.1).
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

    /// E6: `agent.channelUp` from Agent `id`. Nothing to report when no program of the Agent
    /// runs, and a second call while the Channel is `up` emits nothing.
    pub(super) fn channel_up(&self, actor: &Actor, id: &str) -> Result<(), RpcError> {
        self.rail().node(crate::rail::agent_id(id)?)?;
        if actor.kind != ActorKind::Agent || actor.id != id {
            return Err(RpcError::forbidden(format!(
                "only {} may report its Channel",
                self.rail().name_or_gone(id)?
            )));
        }
        let attempt = self.runs().slot(id).map(|slot| slot.attempt().to_owned());
        if let Some(attempt) = attempt {
            self.set_channel(actor.clone(), id, &attempt, Channel::Up);
        }
        Ok(())
    }

    /// E6: whether the live Attempt of `id` has not yet reported its Channel or missed the deadline.
    pub(super) fn channel_pending(&self, id: &str) -> bool {
        channel_in(self.runs().agent(id)) == Some(Channel::Pending)
    }

    /// E6: move the Channel of `attempt` to `channel` and say so, unless it is there already or
    /// the Attempt is no longer the live one.
    pub(super) fn set_channel(&self, by: Actor, id: &str, attempt: &str, channel: Channel) {
        let changed = {
            let mut runs = self.runs();
            let agent = runs
                .agent_mut(id)
                .filter(|agent| agent.slot.attempt() == attempt);
            let current = channel_in(agent.as_deref());
            // `up` is final for an Attempt; `missing` never replaces it.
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
            self.bus.emit(
                by,
                EventData::AgentChannel(ChannelEvent {
                    id: id.to_owned(),
                    channel,
                }),
            );
        }
    }

    /// E6: after `channel_deadline`, an Attempt still `pending` is `missing`.
    pub(super) fn watch_channel(self: &Arc<Self>, id: &str, attempt: &str) {
        let (shared, id, attempt) = (Arc::clone(self), id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            tokio::time::sleep(shared.events.channel_deadline).await;
            shared.set_channel(Actor::daemon(), &id, &attempt, Channel::Missing);
        });
    }

    /// A21: a failed save fails the call, settles the Status to `error` and stops the Terminal,
    /// since `agent.spawn` has already returned by the time a Running Agent can reach here (the
    /// parked window's own save is `finish_starting`'s; A22's resuming is `finish_resuming`'s).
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
        ))) && let Err(publish) = run.publish(&self.bus, actor.clone(), id, status)
        {
            log::warn!("agents: could not announce {id}'s failed save: {publish}");
        }
        self.spawn_kill(run.terminal_id().to_owned());
        err
    }

    /// Fold `observation` into Agent `id`'s Status. A change is announced as `agent.status`, and
    /// the first `SessionStart` Steers the prompt the Agent was spawned with. Returns when, on `clock`, the
    /// adapter wants its next `Observation::Tick`.
    pub(super) fn observe(
        &self,
        actor: Actor,
        id: &str,
        attempt: &str,
        observation: Observation,
    ) -> Result<Option<i64>, RpcError> {
        let name = self.rail().name_or_gone(id)?;
        let first_prompt = fold::first_prompt(&observation);
        let agy_signal =
            matches!(&observation, Observation::Signal(payload) if self.hooks_wake(id, payload))
                .then(|| actor.clone());
        // Git runs before `runs` and `rail` are locked: both gate every Terminal write.
        let tool_git = match &observation {
            Observation::Signal(payload) => self.read_tool_git(id, payload),
            _ => ToolGit::default(),
        };
        // Taken before `runs`, as every other path does, so a rename and a prompt cannot deadlock.
        // U3566c: any Observation may end a turn, and the finish count is saved with its Status.
        let _after = AfterGuards(self);
        let mut rail = Some(self.rail());
        let (prompt, tick_at) = {
            let mut runs = self.runs();
            // A20: an Observation from an earlier Attempt is ignored, never an error to its sender.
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
                    // A21: a Signal naming a conversation of the current Attempt saves it
                    // before being applied (see `fail_conversation_save`).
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
                // A14: a Signal here is parked, in arrival order, for when the Agent is
                // registered, instead of `NOT_FOUND`; anything else cannot arrive this early
                // (`watch` only starts once the Agent is `Running`).
                Some((Slot::Starting { parked, .. }, agent_facts)) => {
                    let Observation::Signal(payload) = observation else {
                        return Err(RpcError::not_found(&name));
                    };
                    Self::own_shell_call(agent_facts, tool_git.shell);
                    hold(id, parked, actor, payload);
                    return Ok(None);
                }
                // A22: a non-ack Signal is parked exactly as `Starting`'s; the ack promotes to
                // `Running` and wakes the pending `agent.resume` (`finish_resuming`).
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

    /// `apply_with` for a caller that holds `runs` and so reads no git for a tool-call Signal: one
    /// parked while its Agent starts or resumes records its edit, not its start commit or shell listing.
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

    /// Fold `observation` into `run`, which `observe` has already found `Running`; `rail`, when
    /// given, is locked by the caller, never here, so a caller draining several Signals under
    /// one `rail`-then-`runs` lock section (`finish_starting`) is never asked to lock it twice.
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
        if !later.is_empty() {
            self.events
                .later
                .queue
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .push_back(later);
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
        // The caller holds `runs`: a woken observer reads the completed fold after unlock.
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
        }
        if facts.starts_input(run) {
            let (id, attempt) = (id.to_owned(), run.attempt().to_owned());
            later.push(Box::new(move |shared| {
                shared.save_input_started(&id, &attempt)
            }));
            run.start_input();
        }
        // The payload is borrowed here, before `decide` consumes it, so no Signal is copied.
        if let Observation::Signal(payload) = &observation {
            self.announce_tool_call(agent_facts, actor, id, run.cwd(), payload, tool_git);
            later.extend(self.advise_permission(&mut agent_facts.prompts, id, payload));
        }
        let before_compactions = run.view().compactions;
        let before_quiet = if run.ended() {
            None
        } else {
            run.view().quiet_since
        };
        let now = (self.clock)();
        for effect in fold::decide(run, id, observation, &facts, now, first_prompt) {
            self.perform(rail.as_deref_mut(), run, agent_facts, id, actor, effect, later)?;
        }
        if run.view().compactions != before_compactions {
            self.rail_view
                .compactions_rev
                .fetch_add(1, std::sync::atomic::Ordering::Release);
        }
        let after_quiet = if run.ended() {
            None
        } else {
            run.view().quiet_since
        };
        if after_quiet != before_quiet {
            self.rail_view.set_quiet(id, after_quiet);
        }
        let prompt = run.release_prompt();
        Ok((prompt, run.view().next_due))
    }

    /// Announced while `runs` is parked, as the Status is, so calls leave in arrival order.
    fn announce_tool_call(
        &self,
        agent_facts: &mut agent::Facts,
        actor: &Actor,
        id: &str,
        cwd: &str,
        payload: &serde_json::Value,
        tool_git: ToolGit,
    ) {
        if let Some((top, head)) = tool_git.start
            && !agent_facts.starts.iter().any(|(each, _)| *each == top)
        {
            agent_facts.starts.push((top, head));
        }
        for path in crate::hooks::writes(payload).paths {
            agent_facts.record(path);
        }
        Self::own_shell_call(agent_facts, tool_git.shell);
        if claude_code::toolcall::fold(&mut agent_facts.tool_call, payload, cwd, (self.clock)())
            && let Some(tracked) = &agent_facts.tool_call
        {
            if claude_code::toolcall::changes_checkout(&tracked.call.tool) {
                self.git.note_tool_call(id);
            }
            if claude_code::toolcall::ran_gh(&tracked.call) {
                self.worktree_holds.ask(id);
            }
            self.bus.emit(
                actor.clone(),
                EventData::AgentToolCall(Box::new(contracts::agent::ToolCallEvent {
                    id: id.to_owned(),
                    call: tracked.call.clone(),
                })),
            );
        }
    }

    /// Do one `Effect` of `fold::decide` under the locks `apply` holds, leaving in `later` what
    /// need not wait there.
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
                    // H12 permits a late submission after refusal. Keep that acknowledgement even
                    // after the Steer's timeout so a coordinator retry need not Resume again.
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
                    self.bus.emit(actor.clone(), EventData::RailChanged);
                }
            }
            Effect::RailChanged => self.bus.emit(actor.clone(), EventData::RailChanged),
            Effect::Completed(completion) => self
                .bus
                .emit(actor.clone(), EventData::AgentCompleted(completion)),
            Effect::SettleSteer => {
                let written = match run.steer().and_then(|steer| steer.slash_written.as_ref()) {
                    None => false,
                    Some(gate) => slash_gate(gate)?,
                };
                if written && let Some(steer) = run.take_steer() {
                    let _ = steer.submitted.send(());
                }
            }
            Effect::AckInterrupt => {
                if let Some(waiting) = run.take_interrupt() {
                    let _ = waiting.send(());
                    claude_code::toolcall::interrupt(&mut agent_facts.tool_call, (self.clock)());
                }
            }
            Effect::Exit => {
                run.exit();
                if let Some(rail) = rail {
                    let agent = crate::rail::agent_id(id)?;
                    rail.detach_terminal(agent)?;
                    if let Some(end) = run.end() {
                        rail.record_run_end(agent, run.attempt(), end)?;
                    }
                    // A removal in flight owns the folder; AF8717e releases only an ended Agent's.
                    if !run.closing()
                        && let Some(worktree) = rail.worktree_of(&rail.node(agent)?)?
                    {
                        self.spawn_release_ended(id, worktree);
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

    /// Announced while `runs` is parked, so announcements leave in the order the Status
    /// changed; `emit` never blocks.
    pub(super) fn publish_status(
        &self,
        run: &mut Run,
        agent_facts: &mut agent::Facts,
        id: &str,
        actor: &Actor,
        status: Status,
    ) -> Result<(), RpcError> {
        // A failed save only costs the reopen its Status; the announcement still leaves.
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
        // U6248b: the raw Status moves the resume table before it is announced.
        let resume_moved = resume_wait::fold(&mut agent_facts.resume, &status, (self.clock)());
        let status =
            crate::rail_view::shown_status(&status, agent_facts.wait, agent_facts.ask.as_ref());
        let status = resume_wait::resuming(&status, agent_facts.resume.as_ref());
        run.publish(&self.bus, actor.clone(), id, status)?;
        if resume_moved {
            self.bus.emit(Actor::daemon(), EventData::RailChanged);
        }
        Ok(())
    }

    /// A9: Claude Code's first `ai-title` renames the row Automatic naming named, once. The
    /// transcript is read after the guards drop; the rename takes them again.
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

    /// Rename `id` to `name`, made unique among its siblings, and announce it.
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
        // The Rail lock also orders publication against RPC renames.
        if node.name != before {
            self.bus.emit(
                actor.clone(),
                EventData::RailRenamed {
                    id: node.base.id,
                    name: node.base.name,
                },
            );
        }
        self.bus.emit(actor.clone(), EventData::RailChanged);
        Ok(())
    }

    /// The first prompt names the Agent, unless a name is settled or automatic naming is off.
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
            // A9: whether or not the prompt had words, Claude Code's title may still name the row.
            run.set_title_pending(true);
            if let Some(name) = name {
                self.rename_automatically(rail, id, actor, name)?;
            }
        }
        Ok(())
    }
}

/// E6: the Channel of the live Attempt of `agent`; `None` when no program runs (a Workstream whose
/// Door never started, an Agent with no live Terminal). An entry of an earlier Attempt reads `pending`.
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

/// `name` when it is a whole number of milliseconds, else `default`.
pub(super) fn bound_from_env(name: &str, default: Duration) -> Duration {
    match std::env::var(name) {
        Ok(ms) => ms.parse().map(Duration::from_millis).unwrap_or_else(|_| {
            log::warn!("agents: {name}={ms:?} is not milliseconds; ignored");
            default
        }),
        Err(_) => default,
    }
}

/// E6: `ROUNDUP_CHANNEL_DEADLINE_MS`, else `CHANNEL_DEADLINE`.
pub(super) fn channel_deadline_from_env() -> Duration {
    bound_from_env("ROUNDUP_CHANNEL_DEADLINE_MS", CHANNEL_DEADLINE)
}

const START_SCREEN_READ: Duration = Duration::from_millis(500);

/// H13: `ROUNDUP_INTERRUPT_BOUND_MS`, else `INTERRUPT_BOUND`.
pub(super) fn interrupt_bound_from_env() -> Duration {
    bound_from_env("ROUNDUP_INTERRUPT_BOUND_MS", INTERRUPT_BOUND)
}

/// Feed one Terminal's titles and its exit to the Agent behind it, and a Tick at the time its
/// adapter asks for one. Only a parked star asks, so the watcher of an idle Agent never wakes.
pub(super) async fn watch(
    shared: Arc<Shared>,
    id: String,
    attempt: Ordinal,
    mut events: Receiver<Arc<EventData>>,
) {
    // DCL3c: an Agent reattached after a Daemon reopen may hold work the first Stop left running.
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
    let mut quiet_read = crate::screen_ask::interval();
    let mut stretch = crate::screen_ask::Stretch::default();
    loop {
        let reading = shared.start_screen(&id).is_some();
        let observation = tokio::select! {
            _ = quiet_read.tick(), if shared.decide.screen_ask_wanted() => {
                shared.screen_ask_step(&id, &attempt, &mut stretch);
                continue;
            }
            _ = screen_read.tick(), if reading => match shared.start_screen(&id) {
                Some(lines) => Observation::Screen(lines),
                None => continue,
            },
            // DCL3, AY12: a Signal (the Stop) or a deferred program status changed what the watcher waits on.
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
                Ok(EventData::TerminalExited(exited)) => {
                    if exited.code.is_none()
                        && let Some(again) = shared.reattach_after_end(&id, &attempt).await
                    {
                        events = again;
                        continue;
                    }
                    Observation::Exit { code: exited.code }
                }
                // A lag loses the oldest events, never the exit: it is the last one sent.
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            },
            () = sleep_until(tick.unwrap_or_else(Instant::now)), if tick.is_some() => Observation::Tick,
        };
        let exited = matches!(observation, Observation::Exit { .. });
        // A Tick is the poll the shared snapshot serves; a Title or Exit changed the table since.
        let max_age = if matches!(observation, Observation::Tick | Observation::Screen(_)) {
            ps_table::MAX_AGE
        } else {
            Duration::ZERO
        };
        let tick_at = match shared.observe(Actor::daemon(), &id, &attempt, observation) {
            Ok(tick_at) => tick_at,
            // `rail.remove` evicts `id` from `runs` once it deletes the node (A16); an Exit
            // already in flight when that happened has nothing left to watch.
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

/// The instant of the adapter's wanted Tick at `tick_at` (Unix milliseconds), if it wants one.
fn tick_after(shared: &Shared, tick_at: Option<i64>) -> Option<Instant> {
    tick_at.map(|at| {
        let wait = u64::try_from(at - (shared.clock)()).unwrap_or(0);
        Instant::now() + Duration::from_millis(wait)
    })
}

#[cfg(test)]
pub(crate) mod a7180_tests;
mod poll;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod u177_tests;

impl Shared {
    /// DCL3: the wake of Agent `id`'s watcher.
    fn table_read_of(&self, id: &str) -> Arc<tokio::sync::Notify> {
        let mut polls = self
            .events
            .table_reads
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Arc::clone(polls.entry(id.to_owned()).or_default())
    }

    /// DCL3: ask Agent `id`'s watcher to read the process table now. A Stop is a Signal, which no
    /// Terminal event follows when the program stays at its prompt.
    pub(super) fn wake_table_read(&self, id: &str) {
        self.table_read_of(id).notify_one();
    }
}

impl Agents {
    /// U504: the observed maker turn at publication capture; absence must never be guessed.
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
