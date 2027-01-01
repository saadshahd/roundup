use super::*;
use crate::core::here;

mod children;

pub(super) struct State {
    /// The same Terminals, behind the seam `stop` and `remove` kill through: real in production,
    /// a fake in the one test that proves a failed kill deletes nothing (A16), since `Terminals`
    /// is a concrete type a test cannot otherwise make fail on demand.
    pub(super) kill: Arc<dyn KillsTerminals>,
    pub(super) lost: std::sync::Mutex<Vec<String>>,
    pub(super) continuing: std::sync::Mutex<std::collections::HashSet<String>>,
    pub(super) terminals_known: std::sync::atomic::AtomicBool,
    pub(super) launch_stops: std::sync::Mutex<std::collections::HashMap<String, Actor>>,
}

pub(super) fn without_terminal(nothing_to_resume: bool, since: i64, finished: u64) -> Status {
    let (kind, label) = match nothing_to_resume {
        true => (
            Kind::Error,
            "Ended before it had a conversation; give its order to a new Agent",
        ),
        false => (Kind::Done, "Terminal closed; resume or start it again"),
    };
    Status {
        kind,
        label: label.into(),
        since,
        finished: finished.to_string(),
        waiting: None,
    }
}

impl Shared {
    pub(super) fn clear_launch_stop(&self, id: &str) {
        if let Ok(mut stops) = self.ending.launch_stops.lock() {
            stops.remove(id);
        }
    }

    pub(super) fn launch_stopped(&self, id: &str) -> Option<Actor> {
        self.ending.launch_stops.lock().ok()?.remove(id)
    }

    pub(super) fn know_terminals(&self) {
        self.ending
            .terminals_known
            .store(true, std::sync::atomic::Ordering::SeqCst);
        self.rail_view.touch();
    }
}

pub struct Continuing {
    shared: Arc<Shared>,
    id: String,
}

impl Drop for Continuing {
    fn drop(&mut self) {
        if let Ok(mut continuing) = self.shared.ending.continuing.lock() {
            continuing.remove(&self.id);
        }
    }
}

/// AF8717e, AF8717f: one release or sweep of ended folders at a time, so two never take the same one.
static FOLDER_TURN: std::sync::Mutex<()> = std::sync::Mutex::new(());

pub(super) fn try_adopt_turn() -> Option<std::sync::MutexGuard<'static, ()>> {
    match FOLDER_TURN.try_lock() {
        Ok(turn) => Some(turn),
        Err(std::sync::TryLockError::Poisoned(e)) => Some(e.into_inner()),
        Err(std::sync::TryLockError::WouldBlock) => None,
    }
}

pub(super) async fn wait_adopt_turn() {
    let _ = crate::lane::unlaned()
        .joined(|| drop(FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner())))
        .await;
}

impl Agents {
    pub fn continuing(&self, id: &str) -> Option<Continuing> {
        self.shared
            .ending
            .continuing
            .lock()
            .ok()?
            .insert(id.to_owned())
            .then(|| Continuing {
                shared: Arc::clone(&self.shared),
                id: id.to_owned(),
            })
    }

    pub fn is_continuing(&self, id: &str) -> bool {
        self.shared
            .ending
            .continuing
            .lock()
            .is_ok_and(|continuing| continuing.contains(id))
    }

    pub async fn note_shutdown(
        &self,
        by: contracts::agent::EndedBy,
    ) -> std::collections::HashSet<String> {
        self.shared
            .on_state(here!(), move |state| {
                let mut waiting = std::collections::HashSet::new();
                for agent in state.runs().values_mut() {
                    let Slot::Running(run) = &mut agent.slot else {
                        continue;
                    };
                    let kind = run.view().status.as_ref().map(|s| s.kind);
                    if matches!(kind, Some(Kind::NeedsYou | Kind::Idle)) {
                        waiting.insert(run.terminal_id().to_owned());
                    } else {
                        run.note_end(by, None);
                    }
                }
                waiting
            })
            .await
    }

    /// Daemon shutdown: end every running Agent's Claude Code through its own exit, concurrently,
    /// and return once each has exited or `CLEAN_EXIT_BOUND` has passed. What is left running is
    /// the caller's to kill.
    pub async fn exit_running(
        &self,
        spare: &std::collections::HashSet<String>,
    ) -> Result<(), RpcError> {
        let nodes = self
            .shared
            .on_state(here!(), |state| state.rail().tree())
            .await?;
        let mut exits = tokio::task::JoinSet::new();
        for terminal_id in nodes
            .into_iter()
            .filter_map(|node| node.terminal_id())
            .filter(|id| !spare.contains(id))
        {
            let terminals = Arc::clone(&self.shared.terminals);
            exits.spawn(async move {
                if let Ok(mut exit) = terminals.subscribe(&terminal_id) {
                    exit_through_claude_code(&terminals, &terminal_id, &mut exit).await;
                }
            });
        }
        while let Some(joined) = exits.join_next().await {
            joined.map_err(RpcError::internal)?;
        }
        Ok(())
    }
}

impl Shared {
    /// AF8717e: save and delete an ended Agent's folder after the end is recorded; a failure
    /// leaves the folder, which a later removal or the low-disk sweep takes.
    pub(super) fn spawn_release_ended(&self, id: &str, worktree: worktree::Worktree) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (git, project) = self
            .git
            .unwatched()
            .at(worktree.location.as_ref(), &self.project_dir);
        let id = id.to_owned();
        let me = self.me.clone();
        let blocking = runtime.clone();
        let reading = runtime.clone();
        runtime.spawn(async move {
            let Some(shared) = me.upgrade() else { return };
            let read = id.clone();
            let worktree = shared
                .on_state(here!(), move |state| {
                    state.refresh_occupied(&read);
                    if worktree.adopted {
                        state.creator_of(&read, &worktree).unwrap_or(worktree)
                    } else {
                        worktree
                    }
                })
                .await;
            drop(shared);
            let _ = blocking
                .spawn_blocking(move || {
                    let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
                    if let Some(shared) = me.upgrade() {
                        let read = id.clone();
                        #[allow(clippy::disallowed_methods)]
                        reading.block_on(
                            shared.on_state(here!(), move |state| state.refresh_occupied(&read)),
                        );
                    }
                    match git.release_ended(&project, &worktree) {
                        Ok(Some(aside)) => {
                            if let Err(err) = worktree::delete_aside(&aside) {
                                log::warn!("agents: could not delete {id}'s ended folder: {err}");
                            }
                        }
                        Ok(None) => {}
                        Err(err) => {
                            log::warn!("agents: could not release {id}'s ended folder: {err}")
                        }
                    }
                })
                .await;
        });
    }

    pub(super) async fn keep_lost(self: &Arc<Self>, id: &str) {
        let Ok(Some(worktree)) = self.worktree_on_core(id).await else {
            return;
        };
        if worktree.adopted || self.node_on_core(id).await.is_ok_and(|node| node.asleep()) {
            return;
        }
        let (read, path) = (id.to_owned(), worktree.path.clone());
        let occupied = self
            .on_state(here!(), move |state| {
                state.refresh_occupied(&read);
                state.shared().git.is_occupied(&path)
            })
            .await;
        if occupied {
            return;
        }
        self.ending
            .lost
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .push(id.to_owned());
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (git, project) = self
            .git
            .unwatched()
            .at(worktree.location.as_ref(), &self.project_dir);
        let id = id.to_owned();
        runtime.spawn_blocking(move || {
            let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
            if let Err(err) = git.save_work(&project, &worktree) {
                log::warn!("agents: could not save {id}'s work at the restart: {err}");
            }
        });
    }

    pub(super) fn spawn_close_owned(&self, id: &str) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let (me, id) = (self.me.clone(), id.to_owned());
        runtime.spawn(async move {
            if let Some(shared) = me.upgrade() {
                shared.close_owned_unless_typed(&id).await;
            }
        });
    }

    /// AF8717f: free disk by saving and deleting ended Agents' folders when the volume holding
    /// the Project's Agent folders is under the Disk floor. Runs at each Agent end and every ten
    /// minutes; an ended folder that cannot go is logged, and nothing ended is not a failure.
    pub(super) fn spawn_sweep(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let me = self.me.clone();
        let blocking = runtime.clone();
        runtime.spawn(async move {
            let Some(shared) = me.upgrade() else { return };
            let entries = shared
                .on_state(here!(), |state| {
                    let entries = state.sweep_entries();
                    if entries.iter().any(|entry| entry.ended) {
                        state.refresh_occupied("");
                    }
                    entries
                })
                .await;
            if entries.iter().all(|entry| !entry.ended) {
                return;
            }
            let (git, project) = (shared.git.bounded(), shared.project_dir.clone());
            drop(shared);
            let _ = blocking
                .spawn_blocking(move || {
                    let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
                    let volume = worktree::PathVolume(project.clone());
                    let (_, failed) =
                        git.sweep_low_disk(&project, &volume, worktree::DISK_FLOOR, entries);
                    for failure in failed {
                        log::warn!("agents: low-disk sweep: {failure}");
                    }
                })
                .await;
        });
    }

    /// AF8717f: sweep every ten minutes until the Daemon ends.
    pub(super) fn start_sweeping(&self) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let me = self.me.clone();
        runtime.spawn(async move {
            let mut every = tokio::time::interval_at(
                tokio::time::Instant::now() + Duration::from_secs(600),
                Duration::from_secs(600),
            );
            loop {
                every.tick().await;
                let Some(shared) = me.upgrade() else { break };
                shared.spawn_sweep();
            }
        });
    }

    /// A21: stop a Terminal in the background, for a failure that must not block the caller
    /// (`observe`'s own `Err` return) and has no actor to attribute a `rail.changed` to.
    pub(super) fn spawn_kill(&self, terminal_id: String) {
        let kill = Arc::clone(&self.ending.kill);
        let terminals = Arc::clone(&self.terminals);
        tokio::spawn(async move {
            if let Err(err) = kill_or_already_gone(&*kill, &terminals, &terminal_id).await {
                log::warn!(
                    "agents: could not stop terminal {terminal_id} after a conversation save \
                     failure: {err}"
                );
            }
        });
    }

    pub(super) async fn stop(self: &Arc<Self>, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Stop, RailPublication::Immediate)
            .await
    }

    pub(super) async fn stop_for_relaunch(
        self: &Arc<Self>,
        actor: Actor,
        id: &str,
    ) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Relaunch, RailPublication::Immediate)
            .await
    }

    /// G5: stop the Agent and delete its node, Worktree directory and branch whatever their
    /// state.
    pub(super) async fn discard(self: &Arc<Self>, actor: Actor, id: &str) -> Result<(), RpcError> {
        let target = id.to_owned();
        let bare = self
            .on_state(here!(), move |state| -> Result<bool, RpcError> {
                Ok(state
                    .rail()
                    .node(crate::rail::agent_id(&target)?)?
                    .worktree()
                    .is_none())
            })
            .await?;
        if bare {
            return Err(RpcError::new(code::NOT_FOUND, format!("no_worktree: {id}")));
        }
        self.end_with(actor, id, Ending::Discard, RailPublication::Immediate)
            .await
    }

    /// A32: stop the Agent and delete its node, leaving its Worktree directory and branch as they
    /// are, whatever their state.
    pub(super) async fn retire(self: &Arc<Self>, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Retire, RailPublication::Immediate)
            .await
    }

    pub(super) async fn end_with(
        self: &Arc<Self>,
        actor: Actor,
        id: &str,
        ending: Ending,
        publication: RailPublication,
    ) -> Result<(), RpcError> {
        let remove = !matches!(
            ending,
            Ending::Stop | Ending::Relaunch | Ending::Asleep(_) | Ending::StopForRemoval
        );
        let claimed = {
            let (id, ending, actor) = (id.to_owned(), ending, actor.clone());
            self.on_state(here!(), move |state| {
                let id = id.as_str();
                let mut rail = state.rail();
                let mut node = rail.node(crate::rail::agent_id(id)?)?;
                let own = rail.worktree_of(&node)?;
                let mut runs = state.runs();
                if !remove
                    && node.terminal_id().is_none()
                    && runs
                        .slot(id)
                        .is_none_or(|s| matches!(s, Slot::Running(r) if r.ended()))
                {
                    return Ok(None);
                }
                if let Ending::Asleep(rest) = ending {
                    return state
                        .shared()
                        .mark_asleep(&mut rail, &mut runs, &node, &actor, rest)
                        .map(|terminal| Some((Some(terminal), None)));
                }
                match runs.slot_mut(id) {
                    Some(Slot::Starting { .. }) if ending == Ending::Stop => {
                        if let Ok(mut stops) = state.shared().ending.launch_stops.lock() {
                            stops.insert(id.to_owned(), actor);
                        }
                        return Ok(None);
                    }
                    Some(Slot::Starting { .. }) => {
                        return Err(RpcError::conflict(format!("{id} is still starting")));
                    }
                    // A22: whichever of a resume, a stop or a remove claims the id first wins.
                    Some(Slot::Resuming { .. }) => {
                        return Err(RpcError::conflict(format!("{id} is resuming")));
                    }
                    Some(Slot::Running(run)) => {
                        if !run.begin_closing() {
                            return Err(RpcError::conflict(format!("{id} is stopping")));
                        }
                        if let Some(door) = node.door_mut() {
                            door.terminal_id = Some(run.terminal_id().to_owned());
                        }
                    }
                    None | Some(Slot::Gone) => {
                        runs.put(id, Slot::Closing);
                    }
                    Some(Slot::ResumeCleanup {
                        terminal_id,
                        pending,
                        error,
                        ..
                    }) => {
                        if *pending {
                            return Err(error.clone());
                        }
                        if let Some(door) = node.door_mut() {
                            door.terminal_id = Some(terminal_id.clone());
                        }
                        *pending = true;
                    }
                    Some(Slot::Closing) => {
                        return Err(RpcError::conflict(format!("{id} is being removed")));
                    }
                }
                Ok(Some((
                    node.terminal_id(),
                    matches!(ending, Ending::Remove | Ending::Discard)
                        .then_some(own)
                        .flatten(),
                )))
            })
            .await?
        };
        let Some((terminal_id, worktree)) = claimed else {
            return Ok(());
        };
        {
            let (id, actor) = (id.to_owned(), actor.clone());
            self.on_state(here!(), move |state| {
                let id = id.as_str();
                let marked = matches!(ending, Ending::Asleep(_));
                let stopped = if !marked
                    && let Some(Agent {
                        slot: Slot::Running(run),
                        facts,
                    }) = state.runs().agent_mut(id)
                {
                    if ending == Ending::Relaunch {
                        run.note_relaunch(true);
                    }
                    let shared = state.shared();
                    shared.apply(None, run, facts, id, &actor, Observation::Stopped, None)?;
                    run.kept_end()
                } else {
                    None
                };
                state.shared().run_later();
                // RS8854: taken after `runs` is released, as the rail's lock comes first.
                if let Some(end) = stopped {
                    state
                        .rail()
                        .record_run_end(crate::rail::agent_id(id)?, &end)?;
                }
                Ok::<(), RpcError>(())
            })
            .await?;
        }
        let killed = match terminal_id {
            Some(terminal_id) => {
                let killed =
                    kill_or_already_gone(&*self.ending.kill, &self.terminals, &terminal_id).await;
                let target = id.to_owned();
                let cleaning = self
                    .on_state(here!(), move |state| {
                        matches!(state.runs().slot(&target), Some(Slot::ResumeCleanup { .. }))
                    })
                    .await;
                if cleaning {
                    match killed {
                        Ok(()) => self.confirm_terminal_exit(&terminal_id).await,
                        Err(err) => Err(err),
                    }
                } else {
                    killed
                }
            }
            None => Ok(()),
        };
        if killed.is_ok()
            && let Some(worktree) = worktree
        {
            let (git, project) = self
                .git
                .bounded()
                .at(worktree.location.as_ref(), &self.project_dir);
            let target = id.to_owned();
            self.on_state(here!(), move |state| state.refresh_occupied(&target))
                .await;
            let removed = crate::lane::unlaned()
                .joined(move || {
                    if ending == Ending::Discard {
                        git.discard(&project, &worktree)
                    } else {
                        // AF8717b: the work is saved to its ref before the directory goes.
                        git.remove_aside(&project, &worktree, false)
                            .map(|aside| aside.into_iter().for_each(worktree::delete_aside_later))
                    }
                })
                .await
                .map_err(RpcError::internal)?;
            if let Err(err) = removed {
                let target = id.to_owned();
                self.on_state(here!(), move |state| {
                    state
                        .rail()
                        .detach_terminal(crate::rail::agent_id(&target)?)
                })
                .await?;
                let target = id.to_owned();
                self.on_state(here!(), move |state| state.release_closing(&target, true))
                    .await;
                if publication == RailPublication::Immediate {
                    self.bus.emit(actor, EventData::RailChanged);
                }
                return Err(err);
            }
        }
        let result = {
            let (target, by) = (id.to_owned(), actor.clone());
            self.on_state(here!(), move |state| {
                let id = target.as_str();
                let mut rail = state.rail();
                let mut runs = state.runs();
                state.shared().events.observed.notify_waiters();
                if let Err(err) = killed {
                    if let Some(Agent {
                        slot: Slot::Running(run),
                        facts,
                    }) = runs.agent_mut(id)
                    {
                        if let Some(awake) = run.release_closing(false) {
                            let shared = state.shared();
                            shared.rail_view.set_quiet(id, run.view().quiet_since);
                            shared.publish_status(run, facts, id, &by, awake)?;
                            rail.forget_run_end(crate::rail::agent_id(id)?)?;
                        }
                    } else if let Some(Slot::ResumeCleanup { pending, .. }) = runs.slot_mut(id) {
                        *pending = false;
                    } else {
                        runs.take(id);
                    }
                    return Err(err);
                }
                let result = if remove {
                    rail.remove(crate::rail::agent_id(id)?)
                } else {
                    rail.detach_terminal(crate::rail::agent_id(id)?)
                };
                if remove {
                    rail.feedback_forget_agent(id)?;
                    // A failed delete keeps the node, so its facts stay with it.
                    if result.is_ok() {
                        state
                            .shared()
                            .events
                            .servers
                            .forget(id, &state.shared().rail_view.data_dir);
                        state.shared().events.inbox.forget(id);
                        runs.forget(id);
                    } else {
                        runs.take(id);
                    }
                } else if let Some(Slot::Running(run)) = runs.slot_mut(id) {
                    run.finish_closing();
                } else if let Some(Slot::ResumeCleanup {
                    old: Some(mut old), ..
                }) = runs.take(id)
                {
                    old.finish_closing();
                    runs.put(id, Slot::Running(*old));
                }
                result?;
                Ok::<(), RpcError>(())
            })
            .await
        };
        result?;
        if publication == RailPublication::Immediate && ending != Ending::StopForRemoval {
            self.bus.emit(actor, EventData::RailChanged);
        }
        if remove {
            // X11, X12: the node's bubbles end with it.
            report_undo(
                "close the node's Terminals",
                self.terminals.close_owned_by(id).await,
            );
        } else {
            self.close_owned_unless_typed(id).await;
        }
        Ok(())
    }
}

impl crate::core::State<'_> {
    pub(super) fn release_closing(&self, id: &str, ended: bool) {
        let mut runs = self.runs();
        self.shared().events.observed.notify_waiters();
        if let Some(Slot::Running(run)) = runs.slot_mut(id) {
            run.release_closing(ended);
        } else if let Some(Slot::ResumeCleanup {
            old: Some(mut old), ..
        }) = runs.take(id)
        {
            old.release_closing(ended);
            runs.put(id, Slot::Running(*old));
        }
    }

    /// SF8878a: tell `git` which folders another live Agent's run records, so a release, removal
    /// or sweep leaves them. `except` is the Agent being released.
    pub(super) fn refresh_occupied(&self, except: &str) {
        let Ok(nodes) = self.rail().tree() else {
            return;
        };
        let runs = self.runs();
        let occupied: Vec<_> = nodes
            .into_iter()
            .filter(|node| node.id != except)
            .filter(|node| {
                node.asleep()
                    || match runs.slot(&node.id) {
                        None => false,
                        Some(Slot::Running(run)) => !run.ended(),
                        Some(_) => true,
                    }
            })
            .filter_map(|node| node.worktree())
            .map(|folder| std::path::PathBuf::from(&folder.path))
            .collect();
        self.shared().git.set_occupied(&occupied);
    }

    fn creator_of(&self, adopter: &str, folder: &worktree::Worktree) -> Option<worktree::Worktree> {
        let rail = self.rail();
        let runs = self.runs();
        rail.tree()
            .ok()?
            .into_iter()
            .filter(|node| node.id != adopter && !node.asleep())
            .filter(|node| match runs.slot(&node.id) {
                None => true,
                Some(Slot::Running(run)) => run.ended(),
                Some(_) => false,
            })
            .filter_map(|node| rail.worktree_of(&node).ok().flatten())
            .find(|other| !other.adopted && other.path == folder.path)
    }

    /// AF8717f: the Agents the low-disk sweep may take a folder from: those whose status is
    /// `done` and whose run is not live. A running Agent is listed, as not ended.
    fn sweep_entries(&self) -> Vec<worktree::Entry> {
        let rail = self.rail();
        let Ok(nodes) = rail.tree() else {
            return Vec::new();
        };
        let runs = self.runs();
        let lost = self
            .shared()
            .ending
            .lost
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        nodes
            .into_iter()
            .filter_map(|node| {
                let status = node.status()?;
                let folder = rail.worktree_of(&node).ok()??;
                if folder.location.is_some() {
                    return None;
                }
                let live = matches!(
                    runs.slot(&node.id),
                    Some(Slot::Running(run)) if !run.ended()
                );
                let kept = lost.iter().any(|id| *id == node.id);
                Some(worktree::Entry {
                    ended: status.kind == contracts::Kind::Done && !live && !kept,
                    last_active: status.since,
                    worktree: folder,
                    id: node.id.clone(),
                })
            })
            .collect()
    }

    pub(super) fn abandon_relaunch(&self, id: &str) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.note_relaunch(false);
        }
    }
}

impl Shared {
    /// ISE8838e: an Agent's Attempt ended, so each Terminal it owns closes with it, unless the
    /// user typed into that one within `TYPED_RECENTLY`.
    async fn close_owned_unless_typed(&self, id: &str) {
        let now = tokio::time::Instant::now();
        for terminal in self.terminals.list().await {
            if terminal.owner.as_deref() != Some(id) || !terminal.running {
                continue;
            }
            let typed = self
                .terminals
                .last_user_input(&terminal.id)
                .is_some_and(|at| now.duration_since(at) < crate::jobs::TYPED_RECENTLY);
            if !typed {
                report_undo(
                    "close a Terminal the ended Agent owned",
                    self.terminals.close(&terminal.id).await,
                );
            }
        }
    }

    /// Kill `terminal` and confirm it no longer runs.
    pub(super) async fn stop_and_confirm(&self, terminal: &str) -> Result<(), RpcError> {
        kill_or_already_gone(&*self.ending.kill, &self.terminals, terminal).await?;
        self.confirm_terminal_exit(terminal).await
    }
}

pub(super) async fn stop_until_gone(
    kill: &dyn KillsTerminals,
    terminals: &Terminals,
    terminal_id: &str,
) -> Result<(), RpcError> {
    let found = match terminals.program_pid(terminal_id) {
        Some(pid) => children::below(pid).await,
        None => Vec::new(),
    };
    kill_or_already_gone(kill, terminals, terminal_id).await?;
    children::end_all(found).await?;
    let deadline = tokio::time::Instant::now() + KILL_WAIT_BOUND;
    let mut ticks = tokio::time::interval(Duration::from_millis(50));
    loop {
        let running = terminals
            .list()
            .await
            .iter()
            .any(|t| t.id == terminal_id && t.running);
        if !running {
            return Ok(());
        }
        if tokio::time::Instant::now() >= deadline {
            return Err(RpcError::unknown_outcome(format!(
                "Terminal {terminal_id} exit not confirmed"
            )));
        }
        ticks.tick().await;
    }
}

/// Kill a Terminal's program and return once it is observably not running (A16) or
/// `KILL_WAIT_BOUND` has passed, whichever comes first: `kill` itself returns as soon as the
/// program is reaped, which can race the Terminal's own reader thread noticing the program's end
/// and flipping `terminal.list`'s `running`, and a descendant left holding the PTY open can keep
/// that race from ever resolving (see `KILL_WAIT_BOUND`). `terminal::Shared::subscribe` checks
/// `handle` under the same lock `finish` clears it under, so subscribing before `kill` runs means
/// the exit event is never missed: either the receiver exists before `finish` publishes it, or
/// `subscribe` already found the Terminal gone and returned `NOT_FOUND`. `terminal_id` may already
/// be gone, from `kill` or from the subscribe, which is not a failure.
pub(super) async fn kill_or_already_gone(
    kill: &dyn KillsTerminals,
    terminals: &Terminals,
    terminal_id: &str,
) -> Result<(), RpcError> {
    let mut exit = terminals.subscribe(terminal_id).ok();
    let ended = if let Some(exit) = exit.as_mut() {
        exit_through_claude_code(terminals, terminal_id, exit).await
    } else {
        false
    };
    if !ended {
        match kill.kill(terminal_id).await {
            Err(err) if err.code != code::NOT_FOUND => return Err(err),
            _ => {}
        }
    }
    // A reaped program can precede the reader's TerminalExited publication.
    // Resume cleanup needs that publication before it can confirm the Terminal stopped.
    if let Some(mut exit) = exit
        && terminals
            .list()
            .await
            .iter()
            .any(|t| t.id == terminal_id && t.running)
    {
        let _ = tokio::time::timeout(KILL_WAIT_BOUND, wait_for_exit(&mut exit)).await;
    }
    Ok(())
}

/// Ask a Terminal's Claude Code to end itself, so it counts the end as a clean one and not as a
/// failed start (`claude_code::EXIT_KEY`), and return whether the Terminal exited within
/// `CLEAN_EXIT_BOUND`. `exit` is the Terminal's own event stream, subscribed before the first
/// press. A `false` is reported on stderr, because the caller then kills the program.
pub(super) async fn exit_through_claude_code(
    terminals: &Terminals,
    terminal_id: &str,
    exit: &mut Receiver<Arc<EventData>>,
) -> bool {
    let presses = async {
        for _ in 0..claude_code::EXIT_PRESSES {
            if let Err(err) = terminals.write(terminal_id, claude_code::EXIT_KEY).await {
                return err;
            }
            tokio::time::sleep(claude_code::EXIT_PRESS_GAP).await;
        }
        std::future::pending().await
    };
    let outcome = tokio::time::timeout(CLEAN_EXIT_BOUND, async {
        tokio::select! {
            () = wait_for_exit(exit) => None,
            () = terminals.wait_program_ended(terminal_id) => None,
            err = presses => Some(err),
        }
    })
    .await;
    match outcome {
        Ok(None) => true,
        // It ended between the subscribe and a press.
        Ok(Some(err)) if err.code == code::NOT_FOUND => true,
        Ok(Some(err)) => {
            log::warn!(
                "agents: could not type Claude Code's exit into terminal {terminal_id}: {err}; killing it"
            );
            false
        }
        Err(_) => {
            log::warn!(
                "agents: Claude Code did not exit within {CLEAN_EXIT_BOUND:?} of its exit keys in terminal {terminal_id}; killing it"
            );
            false
        }
    }
}

/// Wait for a Terminal's own exit event, bounded by the caller. A lag never loses it, since it is
/// always the last event a Terminal sends. `Terminals` lives in an `Arc` for as long as the Daemon
/// does, so the channel this reads never closes while this can run; `Closed` is unreachable but
/// still has to be matched to satisfy `RecvError`.
pub(super) async fn wait_for_exit(events: &mut Receiver<Arc<EventData>>) {
    loop {
        match events.recv().await {
            Ok(event) if matches!(event.as_ref(), EventData::TerminalExited(_)) => return,
            Ok(_) | Err(RecvError::Lagged(_)) => {}
            Err(RecvError::Closed) => return,
        }
    }
}

/// Selected lifecycle calls leave Rail publication to their coordinator.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum RailPublication {
    Immediate,
    Coordinator,
}

/// How `Shared::end_with` ends an Agent's node.
#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Ending {
    /// Stop the program; the node stays on the Rail.
    Stop,
    Relaunch,
    Asleep(crate::Rest),
    /// A34: stop without publishing a Rail change before coordinated removal commits.
    StopForRemoval,
    /// A16: delete the node and its Worktree when landed.
    Remove,
    /// G5: delete the node and its Worktree whatever its state.
    Discard,
    /// A32: delete the node, keep its Worktree.
    Retire,
}

#[cfg(test)]
mod tests;
