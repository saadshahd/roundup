use super::*;
use std::ops::ControlFlow;

use crate::agent::Preface;
use crate::core::here;
use crate::first_prompt::FirstNote;
use crate::steer_error::{SteerError, Typed};

const INBOX_READ: Duration = Duration::from_millis(250);

impl Shared {
    /// A4452a: send the coordination text of `id`'s `attempt` to its Claude inbox on a task of its
    /// own, since `agent.spawn` has returned by now. Nothing is typed; a refused write settles to
    /// the Message states of B3563c, never to Status `error`.
    pub(super) fn steer_first_prompt(&self, id: &str, attempt: &str, prompt: String) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            let probe = (id.clone(), attempt.clone());
            let Some((completion, startup_context)) = shared
                .on_state(here!(), move |state| match state.runs().slot(&probe.0) {
                    Some(Slot::Running(run)) if run.attempt() == probe.1 => {
                        Some((run.first().completion(), run.startup_context()))
                    }
                    _ => None,
                })
                .await
            else {
                return;
            };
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
            let delivery = {
                let (id, attempt) = (id.clone(), attempt.clone());
                shared
                    .on_state(here!(), move |state| {
                        crate::rail::agent_id(&id)
                            .and_then(|agent| state.rail().first_instruction(agent, &attempt))
                    })
                    .await
            }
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
            let claude_agent = node.is_ok_and(|node| {
                node.kind() != NodeKind::Workstream
                    && models::adapter(node.engine().as_deref()).ok()
                        == Some(models::Adapter::ClaudeCode)
            });
            let as_note = !started_by_agent && claude_agent && delivery.is_some();
            let result = if started_by_agent {
                shared.type_first_prompt(&id, &attempt, &prompt).await
            } else {
                if as_note {
                    shared
                        .set_first_note(&id, &attempt, |note| {
                            *note = FirstNote::Sending(Vec::new());
                        })
                        .await;
                }
                let noted = shared
                    .coordinate_with_retries(&id, &attempt, &prompt, delivery.as_deref())
                    .await;
                if as_note {
                    let sent = noted.as_ref().ok().copied();
                    shared
                        .set_first_note(&id, &attempt, move |note| match sent {
                            Some(id) => note.sent(id),
                            None => *note = FirstNote::Off,
                        })
                        .await;
                }
                noted.map(drop)
            };
            if let Some(delivery) = &delivery {
                // A note is delivered when its turn starts, which its receipt records.
                let settled = match &result {
                    Ok(()) if as_note => None,
                    Ok(()) => Some(None),
                    Err(SteerError::Refused(err)) => Some(Some(err.to_string())),
                    Err(SteerError::Uncertain(_)) => None,
                };
                let saved = match settled {
                    Some(refusal) => {
                        let delivery = delivery.clone();
                        shared
                            .on_state(here!(), move |state| match refusal {
                                None => state.rail().instruction_state(
                                    &delivery,
                                    contracts::agent::InstructionState::Submitted,
                                ),
                                Some(why) => state.rail().refuse_instruction(&delivery, &why),
                            })
                            .await
                    }
                    None => Ok(()),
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
            shared.settle_first_prompt(&id, &attempt).await;
            let noted = as_note && result.is_ok();
            if let Some(completion) = completion {
                completion.send_replace(Some(match result {
                    Ok(()) => FirstSteerCompletion::Submitted,
                    Err(SteerError::Refused(_)) => FirstSteerCompletion::Refused,
                    Err(SteerError::Uncertain(_)) => FirstSteerCompletion::Uncertain,
                }));
            }
            if let (true, Some(delivery)) = (noted, &delivery) {
                shared.repeat_unstarted_note(&id, &attempt, delivery).await;
            }
        });
    }

    /// A4452a, A4452d: roundup's own text reaches `id` as a Message to its Claude inbox and writes
    /// no byte to its Terminal. `attempt` fences a stale start. The answer is the Message's id.
    pub(super) async fn coordinate(
        self: &Arc<Self>,
        from: Actor,
        id: &str,
        attempt: Option<&str>,
        text: String,
    ) -> Result<u32, SteerError> {
        let (target, wanted) = (id.to_owned(), attempt.map(str::to_owned));
        let (name, terminal_id) = self
            .on_state(here!(), move |state| {
                let name = state
                    .rail()
                    .name_or_gone(&target)
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                let terminal_id = match state.runs().slot(&target) {
                    Some(Slot::Running(run))
                        if wanted
                            .as_deref()
                            .is_none_or(|attempt| run.attempt() == attempt)
                            && !run.ended()
                            && !run.closing() =>
                    {
                        run.terminal_id().to_owned()
                    }
                    _ => {
                        return Err(SteerError::Refused(PromptError::NotFound {
                            id: target.clone(),
                            name,
                        }));
                    }
                };
                Ok((name, terminal_id))
            })
            .await?;
        match self.wiring.coordinate(from, id.to_owned(), text).await {
            Ok(Delivery::Sent(message)) => Ok(message),
            Ok(Delivery::Refused) => Err(SteerError::Refused(self.not_accepted(
                id,
                name,
                &terminal_id,
                false,
            ))),
            Err(error) => Err(SteerError::Refused(PromptError::Rail(error))),
        }
    }
}

impl Shared {
    /// A26b: a Claude Code Agent whose `roundup` MCP server is on takes its first prompt once that
    /// server has reported its Channel, so a first turn never finds a `roundup` tool missing. The
    /// wait ends at the connection, `first_prompt_bound`, a `missing` Channel, or (TS14) `idle`
    /// with a listening inbox, which can come later than `idle` and sends no event of its own.
    async fn wait_for_channel(self: &Arc<Self>, id: &str, attempt: &str) {
        let mcp = self
            .on_state(here!(), |state| state.rail().get_mcp())
            .await
            .is_ok_and(|mcp| models::mcp_on(self.mcp_env.as_deref(), mcp.on));
        // A Door's Messages already wait for its Channel (B51), so only an Agent's first prompt
        // waits here.
        let waits = self.node_on_core(id).await.is_ok_and(|node| {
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
                let idle = {
                    let (id, attempt) = (id.to_owned(), attempt.to_owned());
                    self.on_state(here!(), move |state| {
                        let runs = state.runs();
                        runs.agent(&id)
                            .filter(|agent| {
                                agent.slot.attempt() == attempt
                                    && channel_in(Some(agent)) == Some(Channel::Pending)
                            })
                            .map(|agent| {
                                matches!(&agent.slot, Slot::Running(run)
                                    if run.view().status.as_ref().is_some_and(|s| s.kind == Kind::Idle))
                            })
                    })
                    .await
                };
                match idle {
                    None => return,
                    Some(true) if self.wiring.inbox_listening(id.to_owned()).await => return,
                    Some(true) => {
                        let _ = tokio::time::timeout(INBOX_READ, observed).await;
                    }
                    Some(false) => observed.await,
                }
            }
        };
        let _ = tokio::time::timeout(self.first_prompt_bound, ready).await;
    }

    /// A5765g: once the Attempt's session has started and is idle, type `text` as its first prompt
    /// and submit it, as a Mode's is typed; the wait is bounded and nothing is typed if it ends.
    async fn type_first_prompt(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        text: &str,
    ) -> Result<(), SteerError> {
        let ready = async {
            loop {
                let observed = self.events.observed.notified();
                let (target, wanted) = (id.to_owned(), attempt.to_owned());
                let settled = self
                    .on_state(here!(), move |state| match state.runs().slot(&target) {
                        Some(Slot::Running(run))
                            if run.attempt() == wanted && !run.ended() && !run.closing() =>
                        {
                            let idle =
                                matches!(&run.view().status, Some(s) if s.kind == Kind::Idle);
                            run.session_started().is_some() && idle
                        }
                        _ => true,
                    })
                    .await;
                if settled {
                    return;
                }
                observed.await;
            }
        };
        let _ = tokio::time::timeout(self.ready_bound, ready).await;
        Arc::clone(self)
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
    }

    /// A7498a: write one `\r` alone to `id`'s Terminal, only while its Kind is still idle and no
    /// Signal has arrived since its prompt was written; a working Agent may sit at a permission
    /// prompt that an Enter would answer (H16). A failed write is logged and the wait runs on.
    async fn write_interrupt(&self, terminal_id: &str) -> Result<(), RpcError> {
        self.terminals
            .write_with(terminal_id, |writer| {
                writer
                    .write_all(&claude_code::submit::interrupt_bytes())
                    .and_then(|()| writer.flush())
                    .map_err(|err| {
                        RpcError::unknown_outcome(format!(
                            "Interrupt bytes may have been written: {err}"
                        ))
                    })
            })
            .await
    }

    async fn press_enter_once(self: &Arc<Self>, id: &str, terminal_id: &str) {
        let (target, terminal) = (id.to_owned(), terminal_id.to_owned());
        let allowed = self
            .on_state(here!(), move |state| match state.runs().slot(&target) {
                Some(Slot::Running(run)) => {
                    run.terminal_id() == terminal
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
            })
            .await;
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
        let (target, wanted) = (id.to_owned(), attempt.to_owned());
        let (name, subscribed) = self
            .shared
            .on_state(here!(), move |state| {
                let name = state
                    .rail()
                    .name_or_gone(&target)
                    .map_err(|error| PromptError::Rail(error.into()))?;
                let runs = state.runs();
                let subscribed = match runs.slot(&target) {
                    Some(Slot::Running(run)) if run.attempt() == wanted => {
                        Some(run.first().subscribe())
                    }
                    _ => None,
                };
                Ok::<_, PromptError>((name, subscribed))
            })
            .await?;
        let missing = || PromptError::NotFound {
            id: id.to_owned(),
            name: name.clone(),
        };
        let mut completion = match subscribed {
            None => return Err(missing()),
            Some(None) => return Ok(FirstSteerCompletion::Refused),
            Some(Some(completion)) => completion,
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
            .map(drop)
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
            .clone()
            .prompt(id, text, None, verbatim, guarded, None)
            .await
            .map_err(PromptError::from)
    }

    pub async fn enter(&self, id: &str) -> Result<(), PromptError> {
        let target = id.to_owned();
        let (name, terminal) = self
            .shared
            .on_state(here!(), move |state| {
                let name = state
                    .rail()
                    .name_or_gone(&target)
                    .map_err(|error| PromptError::Rail(error.into()))?;
                match state.runs().slot(&target) {
                    Some(Slot::Running(run))
                        if !run.ended()
                            && !run.closing()
                            && !run.view().ended
                            && !run.relaunching() =>
                    {
                        match &run.view().status {
                            Some(status) if crate::takes_typing(status) => {
                                Ok((name, run.terminal_id().to_owned()))
                            }
                            status => Err(PromptError::Busy {
                                id: target.clone(),
                                name,
                                kind: status.as_ref().map_or(Kind::Working, |s| s.kind),
                            }),
                        }
                    }
                    _ => Err(PromptError::NotFound {
                        id: target.clone(),
                        name,
                    }),
                }
            })
            .await?;
        self.shared
            .terminals
            .write_when_clear(&terminal, crate::TYPING_QUIET, |writer| {
                writer
                    .write_all(b"\r")
                    .and_then(|()| writer.flush())
                    .map_err(|err| RpcError::unknown_outcome(format!("Enter not written: {err}")))
            })
            .await
            .map_err(PromptError::Rail)?
            .map_err(|wait| Refusal::Wait(wait).error(id, name))
    }

    pub async fn take_preface(&self, id: &str) -> Option<&'static str> {
        let key = id.to_owned();
        self.shared
            .on_state(here!(), move |state| state.shared().take_preface(&key))
            .await
            .map(Preface::text)
    }

    pub async fn hand_over(&self, id: &str, message: u32, text: &str) -> Handover {
        let Ok(agent) = crate::rail::agent_id(id) else {
            return Handover::Typed;
        };
        let (engine, session) = self
            .shared
            .on_state(here!(), move |state| {
                let rail = state.rail();
                let engine = rail.node(agent).ok().and_then(|node| node.engine());
                let session = rail.conversation(agent).ok().flatten().map(|(id, _)| id);
                (engine, session)
            })
            .await;
        if models::adapter(engine.as_deref()) != Ok(models::Adapter::OpenCode) {
            return Handover::Typed;
        }
        let target = id.to_owned();
        let attempt = match self
            .shared
            .on_state(here!(), move |state| match state.runs().slot(&target) {
                Some(Slot::Running(run))
                    if run.side_channel_open()
                        && !run.first().launch_prompt_due()
                        && !run.ended()
                        && !run.closing()
                        && !run.view().ended
                        && !run.relaunching()
                        && run.view().status.as_ref().is_some_and(crate::takes_typing) =>
                {
                    Some(run.attempt().to_owned())
                }
                _ => None,
            })
            .await
        {
            Some(attempt) => attempt,
            None => return Handover::Typed,
        };
        let Some(socket) = opencode::inbox_socket(
            |name| std::env::var_os(name),
            &self.shared.rail_view.data_dir,
            agent,
        ) else {
            return Handover::Typed;
        };
        let text = text.to_owned();
        let reply = crate::lane::unlaned()
            .joined(move || {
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
                let target = id.to_owned();
                self.shared
                    .on_state(here!(), move |state| {
                        if let Some(Slot::Running(run)) = state.runs().slot_mut(&target)
                            && run.attempt() == attempt
                        {
                            run.trip_side_channel();
                        }
                    })
                    .await;
                log::warn!("agents: {id}: plugin did not acknowledge Message {message}: {why}");
                Handover::Unacked(why)
            }
        }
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

const REFUSAL_LINES: usize = 10;

pub(super) fn inbox_write_lined(
    launcher: &claude_code::Launcher,
    runs: &mut HashMap<AgentId, Agent>,
    id: &str,
    notes: &[claude_code::inbox::Entry],
    yolo: bool,
) -> Result<Vec<(u32, Vec<u8>)>, contracts::agent::Inbox> {
    let preface = notes
        .first()
        .and(runs.agent_mut(id))
        .and_then(|agent| agent.facts.preface.take());
    let mut lined = notes.to_vec();
    if let (Some(preface), Some(note)) = (preface, lined.first_mut())
        && !(preface == Preface::Slept && note.from == Actor::user().id)
    {
        note.text = format!("{}\n{}", preface.text(), note.text);
    }
    let written = launcher.inbox_write(id, &lined, yolo);
    if written.is_err()
        && let Some(agent) = runs.agent_mut(id)
    {
        agent.facts.preface = preface;
    }
    written
}

impl Shared {
    fn last_screen(&self, terminal_id: &str) -> Vec<String> {
        let mut screen = self.terminals.read_screen(terminal_id, None).map_or_else(
            |err| vec![format!("(the Terminal could not be read: {err})")],
            |screen| screen.lines,
        );
        screen.retain(|line| !line.trim().is_empty());
        screen.drain(..screen.len().saturating_sub(REFUSAL_LINES));
        screen
    }

    fn not_accepted(&self, id: &str, name: String, terminal_id: &str, typed: bool) -> PromptError {
        PromptError::NotAccepted {
            id: id.to_owned(),
            name,
            typed,
            screen: self.last_screen(terminal_id),
        }
    }

    async fn typed(self: &Arc<Self>, id: &str, name: &str, terminal_id: &str) -> Typed {
        Typed {
            id: id.to_owned(),
            name: self.name_of(id).await.unwrap_or_else(|_| name.to_owned()),
            screen: self.last_screen(terminal_id),
        }
    }

    async fn name_of(self: &Arc<Self>, id: &str) -> Result<String, crate::rail::error::StoreError> {
        let id = id.to_owned();
        self.on_state(here!(), move |state| state.rail().name_or_gone(&id))
            .await
    }

    pub(super) fn take_preface(&self, id: &str) -> Option<Preface> {
        self.runs().agent_mut(id)?.facts.preface.take()
    }

    pub(super) fn owe_preface(&self, id: &str, preface: Preface) {
        if let Some(agent) = self.runs().agent_mut(id) {
            agent.facts.preface = Some(preface);
        }
    }

    pub(super) async fn drop_slept_line(self: &Arc<Self>, id: &str) {
        let id = id.to_owned();
        self.on_state(here!(), move |state| {
            if let Some(agent) = state.runs().agent_mut(&id) {
                agent
                    .facts
                    .preface
                    .take_if(|preface| *preface == Preface::Slept);
            }
        })
        .await;
    }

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
    #[async_recursion::async_recursion]
    pub(super) async fn prompt(
        self: Arc<Self>,
        id: &str,
        text: &str,
        first: Option<&str>,
        verbatim: bool,
        guarded: bool,
        record: Option<PromptRecord>,
    ) -> Result<(), SteerError> {
        let name = self
            .name_of(id)
            .await
            .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
        let not_found = |name: &str| PromptError::NotFound {
            id: id.to_owned(),
            name: name.to_owned(),
        };
        if first.is_none() && record.is_none() && !verbatim && {
            let target = id.to_owned();
            self.on_state(here!(), move |state| state.session_pending(&target))
                .await
        } {
            return self.queue_before_session(id, text).await;
        }
        if first.is_none() {
            self.wait_to_read_paste(id).await;
        }
        let first_attempt = first.map(str::to_owned);
        let record_attempt = record.as_ref().and_then(|record| record.attempt.clone());
        let record_retry_enter = record.as_ref().is_some_and(|record| record.retry_enter);
        let has_record = record.is_some();
        let (terminal_id, attempt, submitted, slash_written) = loop {
            let admitted = {
                let want = admission::Admission {
                    id: id.to_owned(),
                    name: name.clone(),
                    text: text.to_owned(),
                    first: first_attempt.clone(),
                    verbatim,
                    message: guarded,
                    record_attempt: record_attempt.clone(),
                    has_record,
                    retry_enter: record_retry_enter,
                    now: tokio::time::Instant::now(),
                };
                self.on_state(here!(), move |state| Shared::admit(state, &want))
                    .await?
            };
            let mut completion = match admitted {
                ControlFlow::Break(admitted) => break admitted,
                ControlFlow::Continue(completion) => completion,
            };
            completion
                .wait_for(Option::is_some)
                .await
                .map_err(|_| SteerError::Refused(not_found(&name)))?;
        };
        let delivery = {
            let (target, attempt, text) = (id.to_owned(), attempt.clone(), text.to_owned());
            let first = first.is_some();
            let revision = record.as_ref().and_then(|r| r.revision.clone());
            self.on_state(here!(), move |state| {
                let mut rail = state.rail();
                if first {
                    crate::rail::agent_id(&target)
                        .and_then(|id| rail.first_instruction(id, &attempt))
                } else if let Some(revision) = revision {
                    rail.prepare_instruction(&revision, &attempt, &text, false)
                        .map(Some)
                } else {
                    Ok(None)
                }
            })
            .await
        }
        .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
        let preface = if first.is_none() && record.is_none() && !verbatim {
            let target = id.to_owned();
            self.on_state(here!(), move |state| state.shared().take_preface(&target))
                .await
        } else {
            None
        };
        let lined;
        let text = if let Some(preface) = preface {
            lined = format!("{}\n{text}", preface.text());
            lined.as_str()
        } else {
            text
        };
        let retaining = self.me.upgrade();
        let retained_delivery = delivery.clone();
        let bytes = if verbatim {
            claude_code::verbatim_bytes(text)
        } else {
            self.on_a_new_line_after_typing(&terminal_id, claude_code::steer_bytes(text))
        };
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
                let delivery = delivery.clone();
                self.on_state(here!(), move |state| {
                    state.rail().note_instruction_try(&delivery)
                })
                .await
                .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?
            };
            if tries >= crate::ORDER_RETRIES {
                let (delivery, cause) = (delivery.clone(), error.message.clone());
                self.on_state(here!(), move |state| {
                    state.rail().refuse_instruction(&delivery, &cause)
                })
                .await
                .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                break write;
            }
            self.pause_between_tries().await;
        };
        let failure = match (effect, refusal.get()) {
            (Ok(()), Some(refusal)) => {
                let name = self
                    .name_of(id)
                    .await
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                SteerError::Refused(refusal.error(id, name))
            }
            (Err(err), _) if err.code == code::NOT_FOUND => {
                let name = self
                    .name_of(id)
                    .await
                    .map_err(|error| SteerError::Refused(PromptError::Rail(error.into())))?;
                return Err(SteerError::Refused(not_found(&name)));
            }
            (Err(err), _) => {
                log::warn!("agents: could not write the prompt to terminal {terminal_id}: {err}");
                if err.code == code::UNKNOWN_OUTCOME {
                    SteerError::Uncertain(self.typed(id, &name, &terminal_id).await)
                } else {
                    let name = self.name_of(id).await.unwrap_or_else(|_| name.clone());
                    SteerError::Refused(self.not_accepted(id, name, &terminal_id, false))
                }
            }
            (Ok(()), None) => {
                if let Some(written) = record.and_then(|r| r.written)
                    && let Err(error) = written(id)
                {
                    log::warn!("agents: the prompt typed to {id} was not announced: {error}");
                    let typed = self.typed(id, &name, &terminal_id).await;
                    return Err(SteerError::Uncertain(typed));
                }
                let mut submitted = submitted;
                // A7498a, N11547a: a prompt waits `steer_bound` for its receipt, presses Enter
                // once, then waits `receipt_bound`.
                let mut landed = tokio::time::timeout(self.steer_bound, &mut submitted).await;
                if landed.is_err() {
                    self.press_enter_once(id, &terminal_id).await;
                    landed = tokio::time::timeout(self.receipt_bound, &mut submitted).await;
                }
                match landed {
                    Ok(Ok(())) => {
                        let Some(delivery) = delivery else {
                            return Ok(());
                        };
                        let saved = self
                            .on_state(here!(), move |state| {
                                state.rail().instruction_state(
                                    &delivery,
                                    contracts::agent::InstructionState::Submitted,
                                )
                            })
                            .await;
                        let Err(error) = saved else {
                            return Ok(());
                        };
                        log::warn!("agents: the receipt of {id} was not saved: {error}");
                        let typed = self.typed(id, &name, &terminal_id).await;
                        return Err(SteerError::Uncertain(typed));
                    }
                    _ => SteerError::Uncertain(self.typed(id, &name, &terminal_id).await),
                }
            }
        };
        if let (Some(preface), SteerError::Refused(_)) = (preface, &failure) {
            let target = id.to_owned();
            self.on_state(here!(), move |state| {
                state.shared().owe_preface(&target, preface)
            })
            .await;
        }
        let name = self.name_of(id).await.unwrap_or(name);
        let ended = {
            let (target, terminal) = (id.to_owned(), terminal_id.clone());
            self.on_state(here!(), move |state| {
                match state.runs().slot_mut(&target) {
                    Some(Slot::Running(run)) if run.terminal_id() == terminal => {
                        run.take_steer();
                        // An unacknowledged Steer can release input without a Kind change.
                        state.shared().events.observed.notify_waiters();
                        run.ended() || run.closing()
                    }
                    _ => true,
                }
            })
            .await
        };
        // SND1: typed text stays typed whatever became of the Agent, so no caller types it again.
        Err(match failure {
            SteerError::Refused(_) if ended => SteerError::Refused(not_found(&name)),
            failure => failure,
        })
    }
}

mod admission;
mod interrupt;

#[cfg(test)]
mod tests;
