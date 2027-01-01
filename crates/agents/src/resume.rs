#![allow(clippy::disallowed_methods)]
#![deny(clippy::too_many_lines)]

use super::*;
use crate::agent::Preface;
use crate::claude_code::{Holder, Permission};
use crate::core::here;
use crate::id::AgentId;
use tokio::sync::watch;

mod ack_timeout;
mod extras;
mod opencode_store;

/// How one A22 resume runs: how long it waits for the ack and what it continues.
pub(super) struct Resumption<'a> {
    pub ack_bound: Duration,
    /// A conversation (id, cwd) that is not the one the Rail saved.
    pub conversation: Option<(&'a str, &'a str)>,
    /// U7191i: continue `conversation` as a new session (`--fork-session`).
    pub fork: bool,
    pub prompt: Option<String>,
    pub publication: RailPublication,
    pub mode: Option<contracts::agent::ResumeMode>,
    pub permission_mode: Option<contracts::agent::PermissionMode>,
    pub size: (u16, u16),
}

/// What a failed resume gives back: the run it replaced, its Terminal and the waiting caller.
pub(super) struct Abandoned {
    pub old: Option<Box<Run>>,
    pub terminal_id: Option<String>,
    pub done: Done,
}

impl Agents {
    #[must_use]
    pub fn with_resume_ack_bound(self, bound: Duration) -> Self {
        self.configure(|shared| shared.resume_ack_cap = Some(bound))
    }

    /// A22: continue a saved conversation. A2693a's explicit mode also accepts a live Agent
    /// or Door, keeping the serialization slot across stop and launch. Returns only once the
    /// new Attempt's `SessionStart` has acknowledged it (`finish_resuming`) or the attempt is
    /// given up on. Cleanup completes before a failure result; an unconfirmed cleanup keeps
    /// its Terminal identified and `can_resume` false until explicitly stopped. A20's pending
    /// Attempt prevents `agent.stop` and `rail.remove` from crossing cleanup in flight.
    pub(super) async fn resume(
        &self,
        ctx: &Ctx,
        id: &str,
        mode: Option<contracts::agent::ResumeMode>,
        permission_mode: Option<contracts::agent::PermissionMode>,
    ) -> Result<RailNode, RpcError> {
        self.shared.until_slept(id).await;
        let actor = ctx.actor.clone();
        let target = id.to_owned();
        let mode = self
            .shared
            .on_state(here!(), move |state| -> Result<_, RpcError> {
                let id = target.as_str();
                if matches!(
                    state.rail().node(crate::rail::agent_id(id)?)?.kind(),
                    NodeKind::Group | NodeKind::Extension
                ) {
                    return Err(RpcError::conflict("a Group has no program to resume"));
                }
                models::check_permissions(&actor, permission_mode)?;
                // A5213: a Workstream resumes its Door's conversation in the mode it last ran in.
                let rail = state.rail();
                let node = rail.node(crate::rail::agent_id(id)?)?;
                Ok(match (node.kind(), mode) {
                    (_, Some(mode)) => Some(mode),
                    (NodeKind::Group | NodeKind::Extension, _) => {
                        return Err(RpcError::conflict("a Group has no program"));
                    }
                    (NodeKind::Agent, None) => None,
                    (NodeKind::Workstream, None) => {
                        if matches!(state.runs().slot(id), Some(Slot::Running(run)) if !run.ended())
                        {
                            return Err(RpcError::conflict(format!(
                                "{id} is a Workstream whose Door is running"
                            )));
                        }
                        Some(if rail.conversation_yolo(crate::rail::agent_id(id)?)? {
                            contracts::agent::ResumeMode::Yolo
                        } else {
                            contracts::agent::ResumeMode::Normal
                        })
                    }
                })
            })
            .await?;
        self.resume_conversation(
            ctx,
            id,
            Resumption {
                ack_bound: RESUME_ACK_BOUND,
                conversation: None,
                fork: false,
                prompt: None,
                publication: RailPublication::Immediate,
                mode,
                permission_mode,
                size: self.default_terminal_size(),
            },
        )
        .await
    }

    /// A22's launch, acknowledgement, rollback and serialization for an Agent (`agent.resume`) or
    /// a Door (A23's `rail.startDoor`) whose kind the caller has checked. A failure completes
    /// only after Terminal cleanup settles. Unconfirmed cleanup returns UNKNOWN_OUTCOME with
    /// the original error and remaining Terminal id, and refuses Resume until explicit stop.
    pub(super) async fn resume_saved(
        &self,
        ctx: &Ctx,
        id: &str,
        ack_bound: Duration,
        permission_mode: Option<contracts::agent::PermissionMode>,
        size: (u16, u16),
    ) -> Result<RailNode, RpcError> {
        self.shared.until_slept(id).await;
        // A8473g: a live run of the conversation is reattached, never doubled.
        let target = id.to_owned();
        let live = self
            .shared
            .on_state(here!(), move |state| {
                matches!(state.runs().slot(&target), Some(Slot::Running(run)) if !run.ended() && !run.closing())
            })
            .await;
        if live {
            return self.shared.node_on_core(id).await;
        }
        self.resume_conversation(
            ctx,
            id,
            Resumption {
                ack_bound,
                conversation: None,
                fork: false,
                prompt: None,
                publication: RailPublication::Immediate,
                mode: None,
                permission_mode,
                size,
            },
        )
        .await
    }

    pub(super) async fn resume_conversation(
        &self,
        ctx: &Ctx,
        id: &str,
        mut resumption: Resumption<'_>,
    ) -> Result<RailNode, RpcError> {
        let publication = resumption.publication;
        // LP8753a: a program the core lists live for a node with no live run is that run.
        if self.attach_live(id).await {
            if publication == RailPublication::Immediate {
                ctx.emit(EventData::RailChanged);
            }
            return self.shared.node_on_core(id).await;
        }
        if let Some(line) = self.ended_by(id).await.and_then(own_stop_line) {
            resumption.prompt = Some(match resumption.prompt.take() {
                Some(prompt) => format!("{line}\n\n{prompt}"),
                None => line.to_owned(),
            });
        }
        let mut reserved = match self.reserve_resume(ctx, id, &resumption).await? {
            Reservation::Ours(reserved) => reserved,
            Reservation::Joined(mut done) => {
                outcome(&mut done).await.unwrap_or_else(|| Err(lost(id)))?;
                return self.shared.node_on_core(id).await;
            }
        };
        if publication == RailPublication::Immediate {
            ctx.emit(EventData::RailChanged);
        }
        let ended = match self.resume_steps(ctx, id, &mut reserved, resumption).await {
            Ended::Acked(result) => result,
            Ended::Unclaimed(err) => return Err(err),
            // The one rollback. If a promotion won, its completion channel owns cleanup, so the
            // caller waits for it even after the acknowledgement timer.
            Ended::Failed(err) => {
                if !reserved.wakes {
                    let cause = self.shared.start_end_cause(id, &err);
                    let target = id.to_owned();
                    let cause = self
                        .shared
                        .on_state(here!(), move |state| state.stop_a_repeat(&target, cause))
                        .await;
                    self.shared.publish_start_end(id, &reserved.attempt, cause);
                }
                let (target, attempt) = (id.to_owned(), reserved.attempt.clone());
                self.shared
                    .on_state(here!(), move |state| {
                        state.shared().rollback_resume(&target, &attempt, err);
                    })
                    .await;
                outcome(&mut reserved.done_rx)
                    .await
                    .unwrap_or_else(|| Err(lost(id)))
            }
        };
        if publication == RailPublication::Immediate {
            ctx.emit(EventData::RailChanged);
        }
        ended?;
        self.shared.retry_ends().remove(id);
        self.save_current_owner(id, rpc::socket_path().ok()).await;
        self.shared.node_on_core(id).await
    }

    pub(super) async fn ended_by(&self, id: &str) -> Option<contracts::agent::EndedBy> {
        let target = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                let stored = crate::rail::agent_id(&target)
                    .and_then(|id| state.rail().run_end(id))
                    .ok()
                    .flatten()
                    .map(|end| end.ended_by);
                state
                    .runs()
                    .slot(&target)
                    .and_then(Slot::slot_end)
                    .unwrap_or(stored)
            })
            .await
    }

    /// Check the slot, allocate the Attempt and park the old run in `Slot::Resuming`.
    async fn reserve_resume(
        &self,
        ctx: &Ctx,
        id: &str,
        resumption: &Resumption<'_>,
    ) -> Result<Reservation, RpcError> {
        let by_user = ctx.actor.kind == ActorKind::User;
        let target = id.to_owned();
        let conversation = resumption
            .conversation
            .map(|(id, cwd)| (id.to_owned(), cwd.to_owned()));
        let (fork, prompt, mode) = (resumption.fork, resumption.prompt.clone(), resumption.mode);
        self.shared
            .on_state(here!(), move |state| {
                Self::reserve_on_core(
                    state.shared(),
                    &target,
                    conversation,
                    fork,
                    prompt,
                    mode,
                    by_user,
                )
            })
            .await
    }

    fn reserve_on_core(
        shared: &Shared,
        id: &str,
        conversation: Option<(String, String)>,
        fork: bool,
        prompt: Option<String>,
        mode: Option<contracts::agent::ResumeMode>,
        by_user: bool,
    ) -> Result<Reservation, RpcError> {
        let mut rail = shared.rail();
        rail.node(crate::rail::agent_id(id)?)?;
        let slept = rail
            .run_end(crate::rail::agent_id(id)?)?
            .is_some_and(|end| end.ended_by == contracts::agent::EndedBy::Asleep);
        let mut runs = shared.runs();
        if let Some(Slot::Resuming {
            mode: waking, done, ..
        }) = runs.slot(id)
            && slept
            && conversation.is_none()
            && *waking == mode.unwrap_or_default()
        {
            return Ok(Reservation::Joined(done.subscribe()));
        }
        Self::check_slot(&runs, id, mode.is_some())?;
        let saved = match conversation {
            Some(saved) => Some(saved),
            None => rail.conversation(crate::rail::agent_id(id)?)?,
        };
        let saved = match saved {
            Some(saved) => Some(saved),
            None => Self::opencode_store_session(&mut rail, &runs, id)?,
        };
        let Some((conversation_id, saved_cwd)) = saved else {
            let opencode = rail.node(crate::rail::agent_id(id)?)?.engine().as_deref()
                == Some(crate::opencode::engine().0);
            return Err(RpcError::conflict(if opencode {
                format!(
                    "{id} has no saved conversation: OpenCode keeps no conversation to resume. \
                     Its row and Worktree remain; start a new Agent with agent.spawn naming the \
                     same Engine and Model"
                )
            } else {
                format!("{id} has no saved conversation")
            }));
        };
        let relaunched = match runs.slot(id) {
            Some(Slot::Running(run)) if run.relaunching() => Some(run.attempt().to_owned()),
            _ => None,
        };
        let attempt = rail.allocate_attempt(crate::rail::agent_id(id)?)?;
        if let Some(from) = relaunched {
            rail.carry_instructions(crate::rail::agent_id(id)?, &from, attempt.as_str())?;
        }
        shared.events.observed.notify_waiters();
        let mut old = match runs.take(id) {
            Some(Slot::Running(run)) => Some(Box::new(run)),
            _ => None,
        };
        if slept {
            rail.carry_run_end(crate::rail::agent_id(id)?, &attempt)?;
            if let Some(old) = &mut old {
                old.renumber(attempt.clone());
            }
        }
        let (done_tx, done_rx) = watch::channel(None);
        runs.put(
            id,
            Slot::Resuming {
                mode: mode.unwrap_or_default(),
                attempt: attempt.clone(),
                since: (shared.clock)(),
                old,
                conversation_id: conversation_id.clone(),
                fork,
                cwd: saved_cwd.clone(),
                prompt,
                starred: false,
                terminal_id: None,
                parked: VecDeque::new(),
                done: done_tx,
            },
        );
        if let Some(agent) = runs.agent_mut(id) {
            agent.facts.preface = (slept && !by_user).then_some(Preface::Slept);
        }
        Ok(Reservation::Ours(Reserved {
            attempt,
            fork,
            conversation_id,
            saved_cwd,
            done_rx,
            wakes: slept,
        }))
    }

    /// A resume refuses a slot that is starting, stopping, resuming or (without an explicit
    /// mode) running.
    fn check_slot(
        runs: &HashMap<AgentId, Agent>,
        id: &str,
        explicit: bool,
    ) -> Result<(), RpcError> {
        match runs.slot(id) {
            Some(Slot::Starting { .. }) => {
                return Err(RpcError::conflict(format!("{id} is still starting")));
            }
            Some(Slot::Resuming { .. }) => {
                return Err(RpcError::conflict(format!("{id} is already resuming")));
            }
            Some(Slot::Closing) => {
                return Err(RpcError::conflict(format!("{id} is stopping")));
            }
            Some(Slot::ResumeCleanup { error, .. }) => return Err(error.clone()),
            Some(Slot::Running(run)) if run.closing() => {
                return Err(RpcError::conflict(format!("{id} is stopping")));
            }
            Some(Slot::Running(run)) if !run.ended() && !explicit => {
                return Err(RpcError::conflict(format!(
                    "{id}'s program is still running"
                )));
            }
            None | Some(Slot::Running(_) | Slot::Gone) => {}
        }
        Ok(())
    }

    /// FOP5978d and A21: the Worktree or folder the saved conversation continues in is usable.
    async fn verify_resume_cwd(&self, id: &str, saved_cwd: &str) -> Result<(), RpcError> {
        let worktree = self.shared.worktree_of(id)?;
        match &worktree {
            // FOP5978d: continuing in a Worktree of the live Project folder is not a Fork's to do.
            Some(_) if self.shared.git.is_brought(id) => Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                "This Fork cannot resume an Agent that had a Worktree of the live Project folder.",
            )),
            Some(worktree) => {
                let (git, project) = self
                    .shared
                    .git
                    .for_spawn_step()
                    .at(worktree.location.as_ref(), self.project_dir());
                let own = worktree.clone();
                let followed = crate::lane::unlaned()
                    .joined(move || {
                        // AF8717e: an ended Agent's folder was released; resume makes it again.
                        git.make_again(&project, &own)?;
                        git.verify_resumable(&project, &own)
                    })
                    .await
                    .unwrap_or_else(|err| Err(RpcError::internal(err)))?;
                if let Some(branch) = followed {
                    let target = id.to_owned();
                    self.shared
                        .on_state(here!(), move |state| -> Result<_, RpcError> {
                            let node = crate::rail::agent_id(&target)?;
                            state
                                .rail()
                                .follow_worktree_branch(node, &branch)
                                .map_err(RpcError::internal)
                        })
                        .await?;
                }
                Ok(())
            }
            None if Path::new(saved_cwd).is_dir() => Ok(()),
            None => Err(RpcError::from(worktree::WorktreeError::Missing(
                saved_cwd.to_string(),
            ))),
        }
    }

    /// Stop the run being replaced, if it still lives, and wait for its Terminal to exit.
    async fn stop_replaced_run(&self, ctx: &Ctx, id: &str) -> Result<(), RpcError> {
        let stop_terminal = {
            let (target, actor) = (id.to_owned(), ctx.actor.clone());
            self.shared
                .on_state(here!(), move |state| -> Result<_, RpcError> {
                    let id = target.as_str();
                    let mut runs = state.runs();
                    let stop_terminal = match runs.agent_mut(id) {
                        Some(Agent {
                            slot: Slot::Resuming { old: Some(old), .. },
                            facts,
                        }) if !old.ended() => {
                            state.shared().apply(
                                None,
                                old,
                                facts,
                                id,
                                &actor,
                                Observation::Stopped,
                                None,
                            )?;
                            Some(old.terminal_id().to_owned())
                        }
                        _ => None,
                    };
                    drop(runs);
                    state.shared().run_later();
                    Ok(stop_terminal)
                })
                .await?
        };
        if let Some(terminal) = stop_terminal {
            self.shared.stop_and_confirm(&terminal).await?;
            let target = id.to_owned();
            self.shared
                .on_state(here!(), move |state| {
                    if let Some(Slot::Resuming { old: Some(old), .. }) =
                        state.runs().slot_mut(&target)
                    {
                        old.exit();
                    }
                })
                .await;
        }
        Ok(())
    }

    /// RLH1: stop each live process outside the Daemon's Terminals that holds the Agent's
    /// conversation (a Claude Code background session naming its settings file), so the new run
    /// is the only one. The conversation is on disk, so nothing is lost (P9).
    async fn stop_outside_holders(&self, id: &str) -> Result<(), RpcError> {
        let holders = self.outside_holders(id).await?;
        for Holder { pid, .. } in &holders {
            let target =
                nix::unistd::Pid::from_raw(i32::try_from(*pid).map_err(RpcError::internal)?);
            if let Err(err) = nix::sys::signal::kill(target, nix::sys::signal::Signal::SIGTERM)
                && err != nix::errno::Errno::ESRCH
            {
                return Err(RpcError::conflict(format!(
                    "cannot stop process {pid}: {err}"
                )));
            }
        }
        for Holder { pid, name } in holders {
            let target =
                nix::unistd::Pid::from_raw(i32::try_from(pid).map_err(RpcError::internal)?);
            let mut waited = 0;
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            while nix::sys::signal::kill(target, None).is_ok() {
                if waited >= HOLDER_STOP_BOUND_MS {
                    return Err(RpcError::conflict(format!(
                        "process {pid} ({name}) outside roundup still runs {}s after the stop signal",
                        HOLDER_STOP_BOUND_MS / 1000
                    )));
                }
                tick.tick().await;
                waited += 50;
            }
        }
        Ok(())
    }

    /// Every step of a resume after the slot is reserved. A step's failure is returned as
    /// `Ended::Failed` and rolled back once by the caller.
    #[async_recursion::async_recursion]
    async fn resume_steps<'a: 'async_recursion>(
        &self,
        ctx: &Ctx,
        id: &str,
        reserved: &mut Reserved,
        resumption: Resumption<'a>,
    ) -> Ended {
        let Resumption {
            ack_bound,
            conversation: _,
            fork: _,
            prompt,
            publication: _,
            mode,
            permission_mode,
            size,
        } = resumption;
        let attempt = &reserved.attempt;
        if let Err(err) = self.verify_resume_cwd(id, &reserved.saved_cwd).await {
            return Ended::Failed(err);
        }
        if let Err(err) = self.stop_replaced_run(ctx, id).await {
            return Ended::Failed(err);
        }
        if let Err(err) = self.stop_outside_holders(id).await {
            return Ended::Failed(at_step(id, "stop outside holder", err));
        }
        let spawned = match self
            .launch_resumed(id, reserved, mode, permission_mode, size, prompt.as_deref())
            .await
        {
            Ok(spawned) => spawned,
            Err(err) => return Ended::Failed(at_step(id, "launch", err)),
        };
        let terminal_id = spawned.id.clone();
        let observed = self.shared.resume_effect("claim", &terminal_id).await;
        if !self.claim_terminal(id, attempt, &terminal_id).await {
            return Ended::Unclaimed(self.unclaimed_cleanup(id, &terminal_id).await);
        }
        let effect = match observed {
            Ok(()) => self.shared.resume_effect("claimed", &terminal_id).await,
            err => err,
        };
        if effect.is_ok() {
            // An ack that raced ahead of this very claim (parked because the Terminal id was not
            // yet recorded) is acted on now, rather than left parked until the 10 s timeout.
            self.shared.promote_parked_resume_ack_on_core(id).await;
        }
        tokio::spawn(watch(
            Arc::clone(&self.shared),
            id.to_owned(),
            attempt.clone(),
            spawned.events,
        ));
        if let Err(err) = effect {
            return Ended::Failed(err);
        }
        let ack_bound = self
            .shared
            .resume_ack_cap
            .map_or(ack_bound, |cap| cap.min(ack_bound));
        tokio::select! {
            ack = outcome(&mut reserved.done_rx) => {
                Ended::Acked(ack.unwrap_or_else(|| Err(lost(id))))
            }
            () = tokio::time::sleep(ack_bound) => self.ack_bound_ended(id, reserved, &terminal_id, ack_bound).await,
        }
    }

    /// Start the resumed program in the saved cwd, discarding its settings file if it fails.
    async fn launch_resumed(
        &self,
        id: &str,
        reserved: &Reserved,
        mode: Option<contracts::agent::ResumeMode>,
        permission_mode: Option<contracts::agent::PermissionMode>,
        size: (u16, u16),
        prompt: Option<&str>,
    ) -> Result<terminal::Spawned, RpcError> {
        // A21 already saved the effective cwd the original run launched in: when a Worktree is
        // retained, that is some path under it (A21's own cwd is captured after Worktree
        // mapping, any subdirectory kept), never the Worktree's root by itself. The Worktree is
        // only for `verify_resumable`'s Git check; the directory to launch into is always
        // `saved_cwd` as recorded.
        let effective_cwd = PathBuf::from(&reserved.saved_cwd);
        let launch = Launch {
            id,
            attempt: &reserved.attempt,
            cwd: &effective_cwd,
            origin: if reserved.fork {
                Origin::Offshoot(&reserved.conversation_id)
            } else {
                Origin::Resume(&reserved.conversation_id)
            },
            attach: Attach::AfterAck,
            permission: if mode == Some(contracts::agent::ResumeMode::Yolo) {
                Permission::Bypass
            } else {
                permission_mode.into()
            },
            size,
            branch: None,
            base: None,
            prompt,
        };
        let spawned = self.start(launch).await;
        if spawned.is_err() {
            report_undo(
                "delete the Agent's settings file",
                crate::models::discard_launch(&self.dir, id),
            );
        }
        spawned
    }

    /// Record the new Terminal in the Attempt's slot; false when the slot is no longer ours.
    async fn claim_terminal(&self, id: &str, attempt: &Ordinal, terminal_id: &str) -> bool {
        let (id, attempt, terminal_id) = (id.to_owned(), attempt.clone(), terminal_id.to_owned());
        self.shared
            .on_state(here!(), move |state| {
                let mut runs = state.runs();
                match runs.slot_mut(&id) {
                    Some(Slot::Resuming {
                        attempt: active,
                        terminal_id: slot,
                        ..
                    }) if *active == attempt => {
                        *slot = Some(terminal_id);
                        true
                    }
                    _ => false,
                }
            })
            .await
    }

    /// A14's attempt check already keeps a stop/remove from claiming a Resuming id; nothing else
    /// can have. Kept so this can never leave a Terminal unaccounted for if that ever changes.
    async fn unclaimed_cleanup(&self, id: &str, terminal_id: &str) -> RpcError {
        match self.shared.stop_and_confirm(terminal_id).await {
            Ok(()) => RpcError::conflict(format!("{id}: resume no longer pending")),
            Err(cleanup) => RpcError::unknown_outcome(format!(
                "{id}: resume no longer pending; Terminal {terminal_id} cleanup failed or outcome uncertain: {}; do not retry Resume",
                cleanup.message
            )),
        }
    }
}

fn own_stop_line(by: contracts::agent::EndedBy) -> Option<&'static str> {
    use contracts::agent::EndedBy;
    match by {
        EndedBy::AppQuit | EndedBy::DaemonRestart => Some(
            "roundup quit and ended your last turn; the user did not interrupt you. Go on with your order.",
        ),
        EndedBy::Guard => Some(
            "roundup stopped your program and ended your last turn; the user did not interrupt you. Go on with your order.",
        ),
        EndedBy::Asleep
        | EndedBy::UserStop
        | EndedBy::AgentExit
        | EndedBy::HostDied
        | EndedBy::Unknown => None,
    }
}

const START_NEVER_ARRIVED: &str = "its SessionStart signal never arrived";
const START_FOR_OTHER_ATTEMPT: &str = "its SessionStart signal arrived for another Attempt";

/// How long a stopped outside holder gets to exit, in milliseconds.
const HOLDER_STOP_BOUND_MS: u64 = 3000;

/// RLH3: `err` with the step it failed at in its message.
fn at_step(id: &str, step: &str, err: RpcError) -> RpcError {
    RpcError {
        message: format!("{id}: {step} failed: {}", err.message),
        ..err
    }
}

/// A reserved Attempt: its slot is `Slot::Resuming`, with the conversation it continues.
struct Reserved {
    attempt: Ordinal,
    fork: bool,
    conversation_id: String,
    saved_cwd: String,
    done_rx: Settled,
    wakes: bool,
}

pub(super) type Done = watch::Sender<Option<Result<(), RpcError>>>;
type Settled = watch::Receiver<Option<Result<(), RpcError>>>;

enum Reservation {
    Ours(Reserved),
    Joined(Settled),
}

async fn outcome(done: &mut Settled) -> Option<Result<(), RpcError>> {
    done.wait_for(Option::is_some).await.ok()?.clone()
}

fn lost(id: &str) -> RpcError {
    RpcError::unknown_outcome(format!("{id}: resume completion lost; do not retry"))
}

/// How `resume_steps` ended.
enum Ended {
    /// The ack settled the resume, success or the promotion's own failure.
    Acked(Result<(), RpcError>),
    /// The claim was lost: this error is final and nothing is rolled back.
    Unclaimed(RpcError),
    /// A step failed; the caller rolls back once.
    Failed(RpcError),
}

impl Shared {
    /// A8473e: why the start ack timed out: its `SessionStart` signal never arrived, or arrived
    /// for another Attempt.
    fn ack_timeout_cause(&self, id: &str) -> &'static str {
        let foreign = self
            .events
            .foreign_starts
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .remove(id);
        if foreign {
            START_FOR_OTHER_ATTEMPT
        } else {
            START_NEVER_ARRIVED
        }
    }

    /// A8473e, ATE1: the cause a failed resume's end record names: the ack timeout's evidence, else
    /// the step's.
    fn start_end_cause(&self, id: &str, err: &RpcError) -> String {
        err.message
            .split_once(ack_timeout::TIMEOUT_EVIDENCE)
            .map_or_else(
                || format!("{id}: resume rolled back: {}", err.message),
                |(_, evidence)| evidence.to_owned(),
            )
    }

    /// A8473e: the new Attempt of a resume that did not start ends with a record of its own;
    /// roundup ended it, so it is a `guard` end.
    fn publish_start_end(&self, id: &str, attempt: &Ordinal, cause: String) {
        self.announce(
            Actor::daemon(),
            EventData::AgentStatus(Box::new(contracts::agent::StatusEvent {
                ended: true,
                end: Some(contracts::agent::RunEnd {
                    ended_by: contracts::agent::EndedBy::Guard,
                    exit_code: None,
                    cause: Some(cause.clone()),
                }),
                id: id.to_owned(),
                attempt: attempt.clone(),
                status_revision: Ordinal::first(),
                status: Status {
                    kind: Kind::Error,
                    label: cause,
                    since: (self.clock)(),
                    finished: "0".into(),
                    waiting: None,
                },
            })),
        );
    }

    pub(super) async fn resume_effect(
        &self,
        phase: &'static str,
        terminal: &str,
    ) -> Result<(), RpcError> {
        let Some(observer) = self.resume_effect.clone() else {
            return Ok(());
        };
        let terminal = terminal.to_owned();
        crate::lane::unlaned()
            .joined(move || observer(phase, &terminal))
            .await
            .map_err(RpcError::internal)?
    }

    pub(super) async fn confirm_terminal_exit(&self, terminal_id: &str) -> Result<(), RpcError> {
        if self
            .terminals
            .list()
            .await
            .iter()
            .any(|t| t.id == terminal_id && t.running)
        {
            return Err(RpcError::unknown_outcome(format!(
                "Terminal {terminal_id} exit not confirmed"
            )));
        }
        Ok(())
    }

    /// Claim rollback under the same lock as promotion. If promotion won, its completion
    /// channel owns cleanup; the caller must await it even after the acknowledgement timer.
    pub(super) fn rollback_resume(&self, id: &str, attempt: &Ordinal, error: RpcError) {
        let mut runs = self.runs();
        if !matches!(runs.slot(id), Some(Slot::Resuming { attempt: active, .. }) if active == attempt)
        {
            return;
        }
        let Some(Slot::Resuming {
            old,
            terminal_id,
            done,
            ..
        }) = runs.take(id)
        else {
            unreachable!("matched under the same lock")
        };
        self.fail_resume(
            &mut runs,
            id,
            attempt.clone(),
            Abandoned {
                old,
                terminal_id,
                done,
            },
            error,
        );
    }

    /// Keep the Attempt reserved until its only cleanup effect finishes. The task owns the
    /// sender, so dropping an RPC receiver cannot detach cleanup from its ownership record.
    pub(super) fn fail_resume(
        &self,
        runs: &mut HashMap<AgentId, Agent>,
        id: &str,
        attempt: Ordinal,
        abandoned: Abandoned,
        error: RpcError,
    ) {
        let Abandoned {
            old,
            terminal_id,
            done,
        } = abandoned;
        let Some(terminal_id) = terminal_id else {
            if let Some(old) = old {
                runs.put(id, Slot::Running(*old));
            }
            done.send_replace(Some(Err(error)));
            return;
        };
        runs.put(
            id,
            Slot::ResumeCleanup {
                old,
                attempt,
                terminal_id: terminal_id.clone(),
                pending: true,
                error: RpcError::unknown_outcome(format!(
                    "{error}; Terminal {terminal_id} cleanup pending; do not retry Resume"
                )),
            },
        );
        let Some(shared) = self.me.upgrade() else {
            // The Agents are gone: the cleanup stays pending in its slot; tell the caller so.
            done.send_replace(Some(Err(RpcError::unknown_outcome(format!(
                "{error}; Terminal {terminal_id} cleanup pending; do not retry Resume"
            )))));
            return;
        };
        tokio::spawn(Self::finish_cleanup(
            shared,
            id.to_owned(),
            terminal_id,
            error,
            done,
        ));
    }

    async fn finish_cleanup(
        shared: Arc<Shared>,
        id: String,
        terminal_id: String,
        error: RpcError,
        done: Done,
    ) {
        let cleanup = async {
            shared.resume_effect("cleanup", &terminal_id).await?;
            shared.stop_and_confirm(&terminal_id).await
        }
        .await;
        let result = shared
            .on_state(here!(), move |state| {
            let mut runs = state.runs();
            // U7191d: a core that closed or is missing took its programs with it, so the
            // Terminal is gone and the slot frees like a confirmed cleanup.
            match cleanup.or_else(|cleanup| {
                if core_lost(&cleanup) {
                    Ok(())
                } else {
                    Err(cleanup)
                }
            }) {
                Ok(()) => {
                    if let Some(Slot::ResumeCleanup { old: Some(old), .. }) = runs.take(&id) {
                        runs.put(&id, Slot::Running(*old));
                    }
                    error
                }
                Err(cleanup) => {
                    let error = RpcError::unknown_outcome(format!(
                        "{error}; Terminal {terminal_id} cleanup failed or outcome uncertain: {cleanup}; do not retry Resume until the Terminal is stopped"
                    ));
                    if let Some(Slot::ResumeCleanup {
                        pending,
                        error: stored,
                        ..
                    }) = runs.slot_mut(&id)
                    {
                        *pending = false;
                        *stored = error.clone();
                    }
                    error
                }
            }
        })
            .await;
        done.send_replace(Some(Err(result)));
    }
}

/// U7191d: whether `error` says the herdr-core connection closed or the core is missing.
fn core_lost(error: &RpcError) -> bool {
    ["core_closed", "core_missing"]
        .iter()
        .any(|code| error.message.contains(code))
}

#[cfg(test)]
mod tests;
