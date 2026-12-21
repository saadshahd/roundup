use super::*;
use crate::steer_error::SteerError;

impl Shared {
    /// A4452a: send the coordination text of `id`'s `attempt` to its Claude inbox on a task of its
    /// own, since `agent.spawn` has returned by now. Nothing is typed; a refused write settles to
    /// the Message states of B3563c, never to Status `error`.
    pub(super) fn steer_first_prompt(&self, id: &str, attempt: &str, prompt: String) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let (completion, startup_context) = match self.runs().slot(id) {
            Some(Slot::Running(run)) if run.attempt() == attempt => {
                (run.first().completion(), run.startup_context())
            }
            _ => return,
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            let mut prompt = prompt;
            if startup_context {
                let context = async { shared.wiring.context(shared.tree()?, id.clone()).await };
                match tokio::time::timeout(Duration::from_secs(4), context).await {
                    Ok(Ok(Some(text))) => {
                        if let Some(text) = crate::context_fit::fit_context(&text, prompt.len()) {
                            prompt.push_str(&format!(
                                "{}{text}\n</roundup-context>",
                                claude_code::CONTEXT_START
                            ));
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(err)) => log::warn!("agents: no startup Context for {id}: {err}"),
                    Err(_) => log::warn!("agents: startup Context for {id} timed out"),
                }
            }
            shared.wait_for_channel(&id, &attempt).await;
            // U7946c: this task is the spawn's only write of its first prompt, so it lands once,
            // however late `SessionStart` arrives.
            let delivery = crate::rail::agent_id(&id)
                .and_then(|agent| shared.rail().first_instruction(agent, &attempt))
                .unwrap_or_else(|err| {
                    log::warn!("agents: no delivery state for {id}: {err}");
                    None
                });
            // A5765g: a row `project.start` made has no user to type its first turn, and an inbox
            // note leaves an idle Claude waiting, so its prompt is typed and submitted.
            let node = shared.node(&id);
            let started_by_agent = node.as_ref().is_ok_and(|node| {
                node.door()
                    .is_some_and(|door| door.start_attribution.is_some())
            });
            let agent = node.is_ok_and(|node| node.kind() != NodeKind::Workstream);
            let result = if started_by_agent {
                shared.type_first_prompt(&id, &attempt, &prompt).await
            } else {
                let noted = shared
                    .coordinate_with_retries(&id, &attempt, &prompt, delivery.as_deref())
                    .await;
                // U9571a: an Agent whose note started no turn gets the prompt typed. The note is
                // out, so Messages and Steers no longer wait behind it.
                match noted {
                    Ok(()) if agent => {
                        shared.settle_first_prompt(&id, &attempt);
                        shared
                            .type_unread_first_prompt(&id, &attempt, &prompt)
                            .await
                            .unwrap_or(Ok(()))
                    }
                    noted => noted,
                }
            };
            if let Some(delivery) = &delivery {
                let saved = match &result {
                    Ok(()) => shared
                        .rail()
                        .instruction_state(delivery, contracts::agent::InstructionState::Submitted),
                    Err(SteerError::Refused(err)) => {
                        shared.rail().refuse_instruction(delivery, &err.to_string())
                    }
                    Err(SteerError::Uncertain(_)) => Ok(()),
                };
                if let Err(err) = saved {
                    log::warn!("agents: delivery state of {id} not saved: {err}");
                }
                // RC8901h: the delivery state moves a Door's digest line and emits no event of its
                // own, so the digest, which folds events and runs no timer, is told here.
                shared.bus.emit(
                    contracts::Actor::daemon(),
                    contracts::EventData::RailChanged,
                );
            }
            if let Err(err) = &result {
                log::warn!("agents: the coordination text of {id} failed: {err}");
            }
            shared.settle_first_prompt(&id, &attempt);
            if let Some(completion) = completion {
                completion.send_replace(Some(match result {
                    Ok(()) => FirstSteerCompletion::Submitted,
                    Err(SteerError::Refused(_)) => FirstSteerCompletion::Refused,
                    Err(SteerError::Uncertain(_)) => FirstSteerCompletion::Uncertain,
                }));
            }
        });
    }

    /// The first prompt's writer of `id`'s `attempt` is done, so Messages and Steers wait no
    /// more.
    fn settle_first_prompt(&self, id: &str, attempt: &str) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id)
            && run.attempt() == attempt
        {
            run.first_mut().settle();
        }
        self.events.observed.notify_waiters();
    }

    /// A4452a, A4452d: roundup's own text reaches `id` as a Message to its Claude inbox and writes
    /// no byte to its Terminal. `attempt` fences a stale start.
    pub(super) async fn coordinate(
        &self,
        from: Actor,
        id: &str,
        attempt: Option<&str>,
        text: String,
    ) -> Result<(), SteerError> {
        let name = self
            .rail()
            .name_or_gone(id)
            .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
        match self.runs().slot(id) {
            Some(Slot::Running(run))
                if attempt.is_none_or(|attempt| run.attempt() == attempt)
                    && !run.ended()
                    && !run.closing() => {}
            _ => {
                return Err(SteerError::Refused(PromptError::NotFound {
                    id: id.to_owned(),
                    name,
                }));
            }
        }
        match self.wiring.coordinate(from, id.to_owned(), text).await {
            Ok(Delivery::Sent) => Ok(()),
            Ok(Delivery::Refused) => Err(SteerError::Refused(PromptError::NotAccepted {
                id: id.to_owned(),
                name,
            })),
            Err(error) => Err(SteerError::Refused(PromptError::Rail(error))),
        }
    }
}

impl Shared {
    /// A26b: a Claude Code Agent whose `roundup` MCP server is on takes its first prompt once that
    /// server has reported its Channel, so a first turn never finds a `roundup` tool missing. The
    /// wait ends at the connection, or at `first_prompt_bound`, or when the Channel is `missing`;
    /// an Attempt that already reported adds no wait.
    async fn wait_for_channel(&self, id: &str, attempt: &str) {
        let mcp = self
            .rail()
            .get_mcp()
            .is_ok_and(|mcp| models::mcp_on(self.mcp_env.as_deref(), mcp.on));
        // A Door's Messages already wait for its Channel (B51), so only an Agent's first prompt
        // waits here.
        let waits = self.node(id).is_ok_and(|node| {
            node.kind() != NodeKind::Workstream
                && models::adapter(node.engine().as_deref()).ok()
                    == Some(models::Adapter::ClaudeCode)
        });
        if !self.channel_wait || !mcp || !waits {
            return;
        }
        let ready = async {
            loop {
                let observed = self.events.observed.notified();
                let pending = {
                    let runs = self.runs();
                    runs.agent(id).is_some_and(|agent| {
                        agent.slot.attempt() == attempt
                            && channel_in(Some(agent)) == Some(Channel::Pending)
                            && !matches!(&agent.slot, Slot::Running(run)
                                if run.view().status.as_ref().is_some_and(|s| s.kind == Kind::Idle))
                    })
                };
                if !pending {
                    return;
                }
                observed.await;
            }
        };
        let _ = tokio::time::timeout(self.first_prompt_bound, ready).await;
    }

    /// A5765g: once the Attempt's session has started and is idle, type `text` as its first prompt
    /// and submit it, as a Mode's is typed; the wait is bounded and nothing is typed if it ends.
    async fn type_first_prompt(
        &self,
        id: &str,
        attempt: &str,
        text: &str,
    ) -> Result<(), SteerError> {
        let ready = async {
            loop {
                let observed = self.events.observed.notified();
                match self.runs().slot(id) {
                    Some(Slot::Running(run))
                        if run.attempt() == attempt && !run.ended() && !run.closing() =>
                    {
                        let idle = matches!(&run.view().status, Some(s) if s.kind == Kind::Idle);
                        if run.session_started().is_some() && idle {
                            return;
                        }
                    }
                    _ => return,
                }
                observed.await;
            }
        };
        let _ = tokio::time::timeout(self.ready_bound, ready).await;
        self.prompt(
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
    }

    /// A7498a: write one `\r` alone to `id`'s Terminal, only while its Kind is still idle and no
    /// Signal has arrived since its prompt was written; a working Agent may sit at a permission
    /// prompt that an Enter would answer (H16). A failed write is logged and the wait runs on.
    async fn press_enter_once(&self, id: &str, terminal_id: &str) {
        let allowed = match self.runs().slot(id) {
            Some(Slot::Running(run)) => {
                run.terminal_id() == terminal_id
                    && !run.ended()
                    && !run.closing()
                    && run
                        .view()
                        .status
                        .as_ref()
                        .is_some_and(|status| status.kind == Kind::Idle)
                    && run
                        .steer()
                        .is_some_and(|steer| steer.signals == run.signals())
            }
            _ => false,
        };
        if !allowed {
            return;
        }
        let written = self
            .terminals
            .write_with(terminal_id, |writer| {
                writer
                    .write_all(b"\r")
                    .and_then(|()| writer.flush())
                    .map_err(|err| RpcError::unknown_outcome(format!("Enter not written: {err}")))
            })
            .await;
        if let Err(err) = written {
            log::warn!("agents: could not write the Enter to terminal {terminal_id}: {err}");
        }
    }
}

impl Agents {
    /// B6: wait through H19's gate, physical input and acknowledgement for this Attempt.
    /// Every completion accounts for its physical effect; none authorizes a retry.
    /// An error means completion could not be established.
    /// Cancelling this wait changes no effect. No deadline is imposed on the physical
    /// writer: a caller deadline only stops observing, and a later caller may wait again.
    pub async fn first_steer_completion(
        &self,
        id: &str,
        attempt: &str,
    ) -> Result<FirstSteerCompletion, PromptError> {
        let name = self
            .shared
            .rail()
            .name_or_gone(id)
            .map_err(|error| PromptError::Rail(error.into()))?;
        let missing = || PromptError::NotFound {
            id: id.to_owned(),
            name: name.clone(),
        };
        let mut completion = {
            let runs = self.shared.runs();
            let Some(Slot::Running(run)) = runs.slot(id) else {
                return Err(missing());
            };
            if run.attempt() != attempt {
                return Err(missing());
            }
            let Some(completion) = run.first().subscribe() else {
                return Ok(FirstSteerCompletion::Refused);
            };
            completion
        };
        loop {
            if let Some(result) = *completion.borrow_and_update() {
                return Ok(result);
            }
            completion.changed().await.map_err(|_| missing())?;
        }
    }

    /// A4452d: send roundup's own `text` to `id`'s Claude inbox as a Message; no byte is typed.
    pub async fn coordinate(&self, id: &str, text: String) -> Result<(), PromptError> {
        self.shared
            .coordinate(Actor::daemon(), id, None, text)
            .await
            .map_err(PromptError::from)
    }

    pub async fn prompt<'a>(
        &self,
        id: &str,
        text: impl Into<Steer<'a>>,
    ) -> Result<(), PromptError> {
        let (text, verbatim, guarded) = match text.into() {
            Steer::Instruction(text) => (text, false, false),
            Steer::User(text) => (text, true, false),
            Steer::Message(text) => (text, false, true),
        };
        self.shared
            .prompt(id, text, None, verbatim, guarded, None)
            .await
            .map_err(PromptError::from)
    }

    pub async fn hand_over(&self, id: &str, message: u32, text: &str) -> Handover {
        let Ok(agent) = crate::rail::agent_id(id) else {
            return Handover::Typed;
        };
        let (engine, session) = {
            let rail = self.shared.rail();
            let engine = rail.node(agent).ok().and_then(|node| node.engine());
            let session = rail.conversation(agent).ok().flatten().map(|(id, _)| id);
            (engine, session)
        };
        if models::adapter(engine.as_deref()) != Ok(models::Adapter::OpenCode) {
            return Handover::Typed;
        }
        let attempt = match self.shared.runs().slot(id) {
            Some(Slot::Running(run))
                if run.side_channel_open()
                    && !run.ended()
                    && !run.closing()
                    && !run.view().ended
                    && !run.relaunching()
                    && run.view().status.as_ref().is_some_and(crate::takes_typing) =>
            {
                run.attempt().to_owned()
            }
            _ => return Handover::Typed,
        };
        let Some(socket) = opencode::inbox_socket(
            |name| std::env::var_os(name),
            &self.shared.rail_view.data_dir,
            agent,
        ) else {
            return Handover::Typed;
        };
        let text = text.to_owned();
        let reply = tokio::task::spawn_blocking(move || {
            opencode::hand(
                &socket,
                message,
                &text,
                session.as_deref(),
                opencode::REPLY_WITHIN,
            )
        })
        .await
        .unwrap_or_else(|err| opencode::Reply::Unacked(err.to_string()));
        match reply {
            opencode::Reply::Absent => Handover::Typed,
            opencode::Reply::Acked => Handover::Delivered,
            opencode::Reply::Unacked(why) => {
                if let Some(Slot::Running(run)) = self.shared.runs().slot_mut(id)
                    && run.attempt() == attempt
                {
                    run.trip_side_channel();
                }
                log::warn!("agents: {id}: plugin did not acknowledge Message {message}: {why}");
                Handover::Unacked(why)
            }
        }
    }

    /// H11, H13, M7: the user, or an Agent for any other node (AP4), may Steer or Interrupt; an
    /// Extension may not.
    pub(super) fn may_steer(&self, actor: &Actor, id: &str, verb: &str) -> Result<(), RpcError> {
        if actor.kind == ActorKind::Ext {
            return Err(RpcError::forbidden(format!(
                "{} may not {verb} {}",
                actor.id,
                self.rail_name(id)?
            )));
        }
        self.shared.guard_reach(actor, id, false)
    }

    /// M7: a missing node is NOT_FOUND; otherwise an Agent needs Reach, or its own id
    /// when `itself` permits it. This is the same check the Agent's command dispatch uses.
    pub fn guard_reach(&self, actor: &Actor, id: &str, itself: bool) -> Result<(), RpcError> {
        self.shared.guard_reach(actor, id, itself)
    }

    /// M13, B54: whether `actor` may use Terminal `terminal`, whose `owner` is as `terminal.list` says;
    /// `pane_readable` lets an ownerless pane of an Agent in its Reach through, as a read does.
    pub fn guard_terminal_read(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
        pane_readable: bool,
    ) -> Result<(), RpcError> {
        self.shared
            .guard_terminal_read(actor, terminal, owner, pane_readable)
    }

    pub fn not_a_terminal(&self, actor: &Actor, id: &str) -> RpcError {
        let mut message = format!(
            "not found: terminal {id}; a Terminal id is the terminal_id of rail.tree, not an Agent id"
        );
        let nodes = self.shared.rail().tree().ok();
        let named = nodes.and_then(|nodes| {
            let node = nodes
                .into_iter()
                .find(|node| node.id == id && node.kind() == NodeKind::Agent)?;
            let in_reach = actor.kind != contracts::ActorKind::Agent
                || self
                    .shared
                    .reach(&actor.id)
                    .is_ok_and(|reach| reach.contains(id));
            in_reach.then_some(node)
        });
        if let Some(node) = named {
            match node.terminal_id() {
                Some(terminal) => message.push_str(&format!(
                    "; Agent {id} is {name} and its terminal_id is {terminal}",
                    name = node.name
                )),
                None => message.push_str(&format!(
                    "; Agent {id} is {name} and has no running Terminal",
                    name = node.name
                )),
            }
        }
        RpcError::new(code::NOT_FOUND, message)
    }

    pub fn guard_terminal_close(&self, terminal: &str) -> Result<(), RpcError> {
        let owner = self.shared.rail().tree()?.into_iter().find(|node| {
            node.kind() == NodeKind::Agent && node.terminal_id().as_deref() == Some(terminal)
        });
        match owner {
            Some(node) => Err(RpcError::new(
                code::INVALID_PARAMS,
                format!(
                    "terminal {terminal} belongs to Agent {id}; stop it with `rup agent stop {id}`",
                    id = node.id
                ),
            )),
            None => Ok(()),
        }
    }

    /// B53: whether `actor` may ask the App to show Terminal `terminal`.
    pub fn guard_terminal_show(
        &self,
        actor: &Actor,
        terminal: &str,
        owner: Option<&str>,
    ) -> Result<(), RpcError> {
        self.shared.guard_terminal_show(actor, terminal, owner)
    }

    /// M14: whether `actor` may set the Route in `params`.
    pub fn guard_route(&self, actor: &Actor, params: &Value) -> Result<(), RpcError> {
        self.shared.guard_route(actor, params)
    }

    /// M7: log the `wrote` Touch on `rail:<id>` for a call that succeeded.
    /// A5765e: qualify a remote maker for the log without giving it target-local authority.
    pub(super) fn touch_creation(
        ctx: &Ctx,
        id: &str,
        source: Option<&contracts::agent::StartAttribution>,
    ) -> Result<(), RpcError> {
        let actor = match source {
            Some(source) if ctx.actor.kind == contracts::ActorKind::User => contracts::Actor {
                kind: contracts::ActorKind::Agent,
                id: serde_json::to_string(&[&source.project, &source.agent])
                    .map_err(RpcError::internal)?,
                parent: None,
            },
            _ => ctx.actor.clone(),
        };
        ctx.touches
            .record(&actor, contracts::Verb::Wrote, &format!("rail:{id}"))
            .map_err(RpcError::internal)
    }

    pub(super) fn touch_rail(ctx: &Ctx, id: &str) -> Result<(), RpcError> {
        ctx.touch(contracts::Verb::Wrote, &format!("rail:{id}"))
    }
}

#[derive(Clone, Copy)]
enum Refusal {
    Busy(Kind),
    Wait(terminal::Wait),
}

impl Refusal {
    fn error(self, id: &str, name: String) -> PromptError {
        let id = id.to_owned();
        match self {
            Self::Busy(kind) => PromptError::Busy { id, name, kind },
            Self::Wait(wait) => PromptError::Wait { id, name, wait },
        }
    }
}

impl Shared {
    fn refuses_typing(&self, id: &str) -> Option<Kind> {
        match self.runs().slot(id) {
            Some(Slot::Running(run)) => run
                .view()
                .status
                .as_ref()
                .filter(|status| !crate::takes_typing(status))
                .map(|status| status.kind),
            _ => None,
        }
    }

    /// H11, H16: the one place a prompt is written to a Terminal. `first` marks the H12 first
    /// Steer, which goes before any Message. `text` goes out once, as one
    /// bracketed paste and then `\r` as a write of its own, when `id` is `idle`.
    /// User slash commands also accept post-write local-command Signals (A2698a). `first` binds the initial Steer to its Attempt. Nothing is written again on any failure.
    pub(super) async fn prompt(
        &self,
        id: &str,
        text: &str,
        first: Option<&str>,
        verbatim: bool,
        guarded: bool,
        record: Option<PromptRecord>,
    ) -> Result<(), SteerError> {
        let name = self
            .rail()
            .name_or_gone(id)
            .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
        let not_found = |name: &str| PromptError::NotFound {
            id: id.to_owned(),
            name: name.to_owned(),
        };
        if first.is_none() && record.is_none() && !verbatim && self.session_pending(id) {
            return self.queue_before_session(id, text).await;
        }
        let (terminal_id, attempt, submitted, slash_written) = loop {
            let mut completion = {
                let mut runs = self.runs();
                let Some(Slot::Running(run)) = runs.slot_mut(id) else {
                    return Err(SteerError::Refused(match runs.slot(id) {
                        Some(Slot::Starting { .. } | Slot::Resuming { .. }) => PromptError::Busy {
                            id: id.to_owned(),
                            name: name.clone(),
                            kind: Kind::Working,
                        },
                        _ => not_found(&name),
                    }));
                };
                if (run.relaunching() || run.resumed_cold() && !verbatim)
                    && first.is_none()
                    && record.is_none()
                {
                    return Err(SteerError::Refused(PromptError::Busy {
                        id: id.to_owned(),
                        name: name.clone(),
                        kind: Kind::Working,
                    }));
                }
                if first.is_some_and(|attempt| attempt != run.attempt())
                    || run.ended()
                    || run.closing()
                    || run.view().ended
                {
                    return Err(SteerError::Refused(not_found(&name)));
                }
                let kind = run
                    .view()
                    .status
                    .as_ref()
                    .map_or(Kind::Working, |status| status.kind);
                let takes_typing = run.view().status.as_ref().is_some_and(crate::takes_typing);
                if let Some(attempt) = record.as_ref().and_then(|record| record.attempt.as_deref())
                {
                    if run.attempt() != attempt {
                        return Err(SteerError::Refused(not_found(&name)));
                    }
                    let started = run.session_started();
                    if started.is_some_and(|started| {
                        tokio::time::Instant::now() >= started + START_DOOR_ACK_BOUND
                    }) {
                        return Err(SteerError::Refused(PromptError::NotAccepted {
                            id: id.to_owned(),
                            name: name.clone(),
                        }));
                    }
                    if started.is_none() || !run.starred() || kind != Kind::Idle {
                        return Err(SteerError::Refused(PromptError::Busy {
                            id: id.to_owned(),
                            name: name.clone(),
                            kind,
                        }));
                    }
                }
                if !verbatim
                    && first.is_none()
                    && record.is_none()
                    && matches!(kind, Kind::Idle)
                    && self
                        .terminals
                        .read_screen(run.terminal_id(), None)
                        .is_ok_and(|screen| crate::jobs::prompt_holds_text(&screen.lines))
                {
                    return Err(SteerError::Refused(PromptError::Busy {
                        id: id.to_owned(),
                        name: name.clone(),
                        kind,
                    }));
                }
                let ahead = run.first().pending() && first.is_none();
                // An idle Signal can precede the first Steer's task resuming from its ack.
                // Subscribe under the admission lock so Busy cannot miss the final wake-up.
                if ahead
                    && matches!(kind, Kind::Idle | Kind::Error | Kind::Done)
                    && run.first().acknowledged()
                    && let Some(completion) = run.first().subscribe()
                {
                    completion
                } else {
                    if ahead
                        || !takes_typing
                        || run
                            .steer()
                            .is_some_and(|steer| !steer.submitted.is_closed())
                    {
                        return Err(SteerError::Refused(PromptError::Busy {
                            id: id.to_owned(),
                            name: name.clone(),
                            kind,
                        }));
                    }
                    let (steer, submitted) = oneshot::channel();
                    // A7498a: a Mode's first prompt is typed as a Door's is, so a slash command
                    // counts A2698a's acceptances too.
                    let slash_written = (verbatim
                        && (first.is_none() || record.as_ref().is_some_and(|r| r.retry_enter))
                        && text.starts_with('/'))
                    .then(|| Arc::new(Mutex::new(false)));
                    run.wait_for_steer(SteerWait {
                        signals: run.signals(),
                        submitted: steer,
                        slash_written: slash_written.clone(),
                    });
                    // The first Steer stays ahead of Messages through physical completion.
                    if first.is_some() {
                        run.first_mut().begin_write();
                    }
                    break (
                        run.terminal_id().to_owned(),
                        run.ordinal().clone(),
                        submitted,
                        slash_written,
                    );
                }
            };
            completion
                .wait_for(Option::is_some)
                .await
                .map_err(|_| SteerError::Refused(not_found(&name)))?;
        };
        let delivery = {
            let mut rail = self.rail();
            if first.is_some() {
                crate::rail::agent_id(id).and_then(|id| rail.first_instruction(id, &attempt))
            } else if let Some(revision) = record.as_ref().and_then(|r| r.revision.as_deref()) {
                rail.prepare_instruction(revision, &attempt, text, false)
                    .map(Some)
            } else {
                Ok(None)
            }
        }
        .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
        let retaining = self.me.upgrade();
        let retained_delivery = delivery.clone();
        let bytes = if verbatim {
            claude_code::verbatim_bytes(text)
        } else {
            self.on_a_new_line_after_typing(&terminal_id, claude_code::steer_bytes(text))
        };
        let retry_enter = record.as_ref().is_some_and(|r| r.retry_enter);
        let before = self.steer.before_steer.clone();
        let agent = id.to_owned();
        // B6: await the physical effect before starting the submit timeout. An enqueue
        // acknowledgement could otherwise leave bytes to execute after completion.
        let refusal = Arc::new(std::sync::OnceLock::new());
        let effect = loop {
            let write = {
                let (before, agent, bytes) = (before.clone(), agent.clone(), bytes.clone());
                let (retaining, retained_delivery) = (retaining.clone(), retained_delivery.clone());
                let slash_written = slash_written.clone();
                let refused = Arc::clone(&refusal);
                let effect = move |writer: &mut dyn std::io::Write| {
                    if guarded
                        && let Some(shared) = &retaining
                        && let Some(kind) = shared.refuses_typing(&agent)
                    {
                        let _ = refused.set(Refusal::Busy(kind));
                        return Ok(());
                    }
                    if let Some(before) = before {
                        before(&agent)?;
                    }
                    if let (Some(shared), Some(delivery)) = (&retaining, &retained_delivery) {
                        shared.rail().instruction_state(
                            delivery,
                            contracts::agent::InstructionState::Uncertain,
                        )?;
                    }
                    claude_code::submit::write_submitted(writer, &bytes, slash_written.as_deref())
                        .map_err(|err| {
                            RpcError::unknown_outcome(format!(
                                "Steer bytes may have been written: {err}"
                            ))
                        })
                };
                if guarded {
                    self.terminals
                        .write_when_clear(&terminal_id, crate::TYPING_QUIET, effect)
                        .await
                        .map(|clear| {
                            if let Err(why) = clear {
                                let _ = refusal.set(Refusal::Wait(why));
                            }
                        })
                } else {
                    self.terminals.write_with(&terminal_id, effect).await
                }
            };
            let (Err(error), Some(delivery)) = (&write, &delivery) else {
                break write;
            };
            if error.code == code::UNKNOWN_OUTCOME {
                break write;
            }
            // R8883a: a write known not to have reached the session is made again; R8883b: the
            // last cause is kept for the parent to read.
            let tries = if error.code == code::NOT_FOUND {
                crate::ORDER_RETRIES
            } else {
                self.rail()
                    .note_instruction_try(delivery)
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?
            };
            if tries >= crate::ORDER_RETRIES {
                self.rail()
                    .refuse_instruction(delivery, &error.message)
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                break write;
            }
            self.pause_between_tries().await;
        };
        let failure = match (effect, refusal.get()) {
            (Ok(()), Some(refusal)) => {
                let name = self
                    .rail()
                    .name_or_gone(id)
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                SteerError::Refused(refusal.error(id, name))
            }
            (Err(err), _) if err.code == code::NOT_FOUND => {
                let name = self
                    .rail()
                    .name_or_gone(id)
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                return Err(SteerError::Refused(not_found(&name)));
            }
            (Err(err), _) => {
                log::warn!("agents: could not write the prompt to terminal {terminal_id}: {err}");
                let reason = PromptError::NotAccepted {
                    id: id.to_owned(),
                    name: self
                        .rail()
                        .name_or_gone(id)
                        .map_err(|error| SteerError::Uncertain(PromptError::Rail(error.into())))?,
                };
                if err.code == code::UNKNOWN_OUTCOME {
                    SteerError::Uncertain(reason)
                } else {
                    SteerError::Refused(reason)
                }
            }
            (Ok(()), None) => {
                if let Some(written) = record.and_then(|r| r.written) {
                    // The bytes are already in the Terminal: a failed announcement is uncertain.
                    written(id).map_err(|error| SteerError::Uncertain(PromptError::Rail(error)))?;
                }
                let mut submitted = submitted;
                // A7498a: a first prompt waits `steer_bound` for its receipt, presses Enter once,
                // then waits `receipt_bound`; any other Steer waits `steer_bound` only.
                let mut landed = tokio::time::timeout(self.steer_bound, &mut submitted).await;
                if retry_enter && landed.is_err() {
                    self.press_enter_once(id, &terminal_id).await;
                    landed = tokio::time::timeout(self.receipt_bound, &mut submitted).await;
                }
                match landed {
                    Ok(Ok(())) => {
                        if let Some(delivery) = delivery {
                            self.rail()
                                .instruction_state(
                                    &delivery,
                                    contracts::agent::InstructionState::Submitted,
                                )
                                .map_err(|error| {
                                    SteerError::Uncertain(PromptError::Rail(error.into()))
                                })?;
                        }
                        return Ok(());
                    }
                    _ => SteerError::Uncertain(PromptError::NotAccepted {
                        id: id.to_owned(),
                        name: self.rail().name_or_gone(id).map_err(|error| {
                            SteerError::Uncertain(PromptError::Rail(error.into()))
                        })?,
                    }),
                }
            }
        };
        let name = self
            .rail()
            .name_or_gone(id)
            .map_err(|error| SteerError::Uncertain(PromptError::Rail(error.into())))?;
        let mut runs = self.runs();
        let ended = match runs.slot_mut(id) {
            Some(Slot::Running(run)) if run.terminal_id() == terminal_id => {
                run.take_steer();
                // An unacknowledged Steer can release input without a Kind change.
                self.events.observed.notify_waiters();
                run.ended() || run.closing()
            }
            _ => true,
        };
        Err(if ended {
            match failure {
                SteerError::Refused(_) => SteerError::Refused(not_found(&name)),
                SteerError::Uncertain(_) => SteerError::Uncertain(not_found(&name)),
            }
        } else {
            failure
        })
    }
    /// H13, H16: the other place a Terminal is written on an Agent's behalf. One `ESC` goes out
    /// when `id` has a turn to end; this returns when the Agent's title shows it is no longer
    /// working (`Kind::Idle`) or a question's Kind leaves `needs-you` (H4702a). Physical completion precedes the title timeout; `NOT_ACKED`
    /// means the Escape was written but its outcome is uncertain. Nothing is retried.
    fn quiet_prompt_ends_turn(&self, id: &str, terminal_id: &str) -> bool {
        let attempt = match self.runs().slot(id) {
            Some(Slot::Running(run)) => run.attempt().to_owned(),
            _ => return false,
        };
        let quiet = self
            .terminals
            .read_screen(terminal_id, None)
            .is_ok_and(|screen| claude_code::starting::quiet_prompt(&screen.lines));
        if !quiet
            || self
                .observe(Actor::daemon(), id, &attempt, Observation::QuietPrompt)
                .is_err()
        {
            return false;
        }
        let idle = matches!(
            self.runs().slot(id),
            Some(Slot::Running(run))
                if run.view().status.as_ref().is_some_and(|status| status.kind == Kind::Idle)
        );
        if idle && let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.take_interrupt();
        }
        idle
    }

    pub(super) async fn interrupt(&self, id: &str) -> Result<(), RpcError> {
        let name = self.rail().name_or_gone(id)?;
        let not_found = || RpcError::not_found(format!("{name} is not running"));
        let (terminal_id, acked) = {
            let mut runs = self.runs();
            let Some(Slot::Running(run)) = runs.slot_mut(id) else {
                return Err(match runs.slot(id) {
                    Some(Slot::Starting { .. } | Slot::Resuming { .. }) => RpcError::new(
                        code::NOT_RUNNING,
                        format!("{name} has no turn to interrupt yet"),
                    ),
                    _ => not_found(),
                });
            };
            if run.ended() || run.closing() {
                return Err(not_found());
            }
            let kind = run
                .view()
                .status
                .as_ref()
                .map_or(Kind::Working, |status| status.kind);
            if matches!(kind, Kind::Idle | Kind::Done | Kind::Error) {
                return Err(RpcError::new(
                    code::NOT_RUNNING,
                    format!("{name} is {kind:?}, with no turn to interrupt"),
                ));
            }
            if run.interrupt_waiting() {
                return Err(RpcError::conflict(format!(
                    "{name} is already being interrupted"
                )));
            }
            let (waiting, acked) = oneshot::channel();
            run.wait_for_interrupt(waiting);
            (run.terminal_id().to_owned(), acked)
        };
        // B6: an enqueue acknowledgement cannot bound the Escape's effect. Await its
        // physical completion so no timeout result leaves a future write behind.
        let written = self
            .terminals
            .write_with(&terminal_id, |writer| {
                writer
                    .write_all(&claude_code::submit::interrupt_bytes())
                    .and_then(|()| writer.flush())
                    .map_err(|err| {
                        RpcError::unknown_outcome(format!(
                            "Interrupt bytes may have been written: {err}"
                        ))
                    })
            })
            .await;
        if written.is_ok() {
            // TS11: the Esc may leave no title, so the watcher reads the Adapter's next Tick now.
            self.wake_table_read(id);
        }
        let error = match written {
            Err(err) => {
                let name = self.rail().name_or_gone(id)?;
                log::warn!(
                    "agents: could not write the interrupt to terminal {terminal_id}: {err}"
                );
                if err.code == code::UNKNOWN_OUTCOME {
                    RpcError::unknown_outcome(format!(
                        "{name}: Interrupt outcome uncertain; do not retry: {err}"
                    ))
                } else {
                    RpcError::new(
                        err.code,
                        format!("{name}: Interrupt refused; no bytes written: {err}"),
                    )
                }
            }
            Ok(()) => match tokio::time::timeout(self.steer.interrupt_bound, acked).await {
                Ok(Ok(())) => return Ok(()),
                _ if self.quiet_prompt_ends_turn(id, &terminal_id) => return Ok(()),
                _ => {
                    let name = self.rail().name_or_gone(id)?;
                    log::warn!("agents: {id}: the title did not change after the interrupt");
                    RpcError::new(code::NOT_ACKED, self.unacked_interrupt(id, &name))
                }
            },
        };
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.take_interrupt();
        }
        Err(error)
    }
}

#[cfg(test)]
mod tests;
