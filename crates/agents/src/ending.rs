use super::*;

pub(super) struct State {
    /// The same Terminals, behind the seam `stop` and `remove` kill through: real in production,
    /// a fake in the one test that proves a failed kill deletes nothing (A16), since `Terminals`
    /// is a concrete type a test cannot otherwise make fail on demand.
    pub(super) kill: Arc<dyn KillsTerminals>,
    pub(super) lost: std::sync::Mutex<Vec<String>>,
    pub(super) continuing: std::sync::Mutex<std::collections::HashSet<String>>,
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

    pub fn note_shutdown(
        &self,
        by: contracts::agent::EndedBy,
    ) -> std::collections::HashSet<String> {
        let mut waiting = std::collections::HashSet::new();
        for agent in self.shared.runs().values_mut() {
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
    }

    /// Daemon shutdown: end every running Agent's Claude Code through its own exit, concurrently,
    /// and return once each has exited or `CLEAN_EXIT_BOUND` has passed. What is left running is
    /// the caller's to kill.
    pub async fn exit_running(
        &self,
        spare: &std::collections::HashSet<String>,
    ) -> Result<(), RpcError> {
        let nodes = self.shared.rail().tree()?;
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
    pub(super) fn release_closing(&self, id: &str, ended: bool) {
        let mut runs = self.runs();
        self.events.observed.notify_waiters();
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
            .filter(|node| match runs.slot(&node.id) {
                None => false,
                Some(Slot::Running(run)) => !run.ended(),
                Some(_) => true,
            })
            .filter_map(|node| node.worktree())
            .map(|folder| std::path::PathBuf::from(&folder.path))
            .collect();
        self.git.set_occupied(&occupied);
    }

    fn creator_of(&self, adopter: &str, folder: &worktree::Worktree) -> Option<worktree::Worktree> {
        let rail = self.rail();
        let runs = self.runs();
        rail.tree()
            .ok()?
            .into_iter()
            .filter(|node| node.id != adopter)
            .filter(|node| match runs.slot(&node.id) {
                None => true,
                Some(Slot::Running(run)) => run.ended(),
                Some(_) => false,
            })
            .filter_map(|node| rail.worktree_of(&node).ok().flatten())
            .find(|other| !other.adopted && other.path == folder.path)
    }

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
        runtime.spawn_blocking(move || {
            let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
            // Read on the blocking thread: the end that spawned this still holds the locks.
            let Some(shared) = me.upgrade() else { return };
            shared.refresh_occupied(&id);
            let worktree = if worktree.adopted {
                shared.creator_of(&id, &worktree).unwrap_or(worktree)
            } else {
                worktree
            };
            drop(shared);
            match git.release_ended(&project, &worktree) {
                Ok(Some(aside)) => {
                    if let Err(err) = worktree::delete_aside(&aside) {
                        log::warn!("agents: could not delete {id}'s ended folder: {err}");
                    }
                }
                Ok(None) => {}
                Err(err) => log::warn!("agents: could not release {id}'s ended folder: {err}"),
            }
        });
    }

    pub(super) fn keep_lost(&self, id: &str) {
        let Ok(Some(worktree)) = self.worktree_of(id) else {
            return;
        };
        if worktree.adopted {
            return;
        }
        self.refresh_occupied(id);
        if self.git.is_occupied(&worktree.path) {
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

    /// AF8717f: the Agents the low-disk sweep may take a folder from: those whose status is
    /// `done` and whose run is not live. A running Agent is listed, as not ended.
    fn sweep_entries(&self) -> Vec<worktree::Entry> {
        let rail = self.rail();
        let Ok(nodes) = rail.tree() else {
            return Vec::new();
        };
        let runs = self.runs();
        let lost = self.ending.lost.lock().unwrap_or_else(|e| e.into_inner());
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

    /// AF8717f: free disk by saving and deleting ended Agents' folders when the volume holding
    /// the Project's Agent folders is under the Disk floor. Runs at each Agent end; an ended
    /// folder that cannot go is logged, and nothing ended is not a failure.
    pub(super) fn spawn_sweep(&self) {
        self.spawn_sweep_mode(false);
    }

    fn spawn_sweep_ended(&self) {
        self.spawn_sweep_mode(true);
    }

    fn spawn_sweep_mode(&self, all_ended: bool) {
        let Ok(runtime) = tokio::runtime::Handle::try_current() else {
            return;
        };
        let me = self.me.clone();
        // The entries are read on the blocking thread: an Agent's end calls this while it
        // owns the Rail and run locks, and reading them here would wait on itself.
        runtime.spawn_blocking(move || {
            let Some(shared) = me.upgrade() else { return };
            let entries = shared.sweep_entries();
            if entries.iter().all(|entry| !entry.ended) {
                return;
            }
            let (git, project) = (shared.git.bounded(), shared.project_dir.clone());
            let _turn = FOLDER_TURN.lock().unwrap_or_else(|e| e.into_inner());
            shared.refresh_occupied("");
            drop(shared);
            let (_, failed) = if all_ended {
                git.sweep_ended(&project, entries)
            } else {
                let volume = worktree::PathVolume(project.clone());
                git.sweep_low_disk(&project, &volume, worktree::DISK_FLOOR, entries)
            };
            for failure in failed {
                log::warn!("agents: sweep: {failure}");
            }
        });
    }

    /// AF8717f: sweep every ten minutes until the Daemon ends, releasing any missed ended folders.
    pub(super) fn start_sweeping(&self) {
        self.watch_project();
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
                shared.spawn_sweep_ended();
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

    pub(super) async fn stop(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Stop, RailPublication::Immediate)
            .await
    }

    pub(super) async fn stop_for_relaunch(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Relaunch, RailPublication::Immediate)
            .await
    }

    pub(super) fn abandon_relaunch(&self, id: &str) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.note_relaunch(false);
        }
    }

    /// G5: stop the Agent and delete its node, Worktree directory and branch whatever their
    /// state.
    pub(super) async fn discard(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        if self
            .rail()
            .node(crate::rail::agent_id(id)?)?
            .worktree()
            .is_none()
        {
            return Err(RpcError::new(code::NOT_FOUND, format!("no_worktree: {id}")));
        }
        self.end_with(actor, id, Ending::Discard, RailPublication::Immediate)
            .await
    }

    /// A32: stop the Agent and delete its node, leaving its Worktree directory and branch as they
    /// are, whatever their state.
    pub(super) async fn retire(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Retire, RailPublication::Immediate)
            .await
    }

    #[async_recursion::async_recursion]
    pub(super) async fn end_with(
        &self,
        actor: Actor,
        id: &str,
        ending: Ending,
        publication: RailPublication,
    ) -> Result<(), RpcError> {
        let remove = !matches!(
            ending,
            Ending::Stop | Ending::Relaunch | Ending::Idle | Ending::StopForRemoval
        );
        let (terminal_id, worktree) = {
            let rail = self.rail();
            let mut node = rail.node(crate::rail::agent_id(id)?)?;
            let own = rail.worktree_of(&node)?;
            let mut runs = self.runs();
            if !remove
                && node.terminal_id().is_none()
                && runs
                    .slot(id)
                    .is_none_or(|s| matches!(s, Slot::Running(r) if r.ended()))
            {
                return Ok(());
            }
            match runs.slot_mut(id) {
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
            (
                node.terminal_id(),
                matches!(ending, Ending::Remove | Ending::Discard)
                    .then_some(own)
                    .flatten(),
            )
        };
        let stopped = if let Some(Agent {
            slot: Slot::Running(run),
            facts,
        }) = self.runs().agent_mut(id)
        {
            if ending == Ending::Idle {
                run.note_end(contracts::agent::EndedBy::Idle, None);
            }
            if ending == Ending::Relaunch {
                run.note_relaunch(true);
            }
            self.apply(None, run, facts, id, &actor, Observation::Stopped, None)?;
            run.end().map(|end| (run.attempt().to_owned(), end.clone()))
        } else {
            None
        };
        self.run_later();
        // RS8854: taken after `runs` is released, as the rail's lock comes first.
        if let Some((attempt, end)) = stopped {
            self.rail()
                .record_run_end(crate::rail::agent_id(id)?, &attempt, &end)?;
        }
        let killed = match terminal_id {
            Some(terminal_id) => {
                let killed =
                    kill_or_already_gone(&*self.ending.kill, &self.terminals, &terminal_id).await;
                if matches!(self.runs().slot(id), Some(Slot::ResumeCleanup { .. })) {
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
            self.refresh_occupied(id);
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
                self.rail().detach_terminal(crate::rail::agent_id(id)?)?;
                self.release_closing(id, true);
                if publication == RailPublication::Immediate {
                    self.bus.emit(actor, EventData::RailChanged);
                }
                return Err(err);
            }
        }
        let result = {
            let mut rail = self.rail();
            let mut runs = self.runs();
            self.events.observed.notify_waiters();
            if let Err(err) = killed {
                if let Some(Slot::Running(run)) = runs.slot_mut(id) {
                    run.release_closing(false);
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
                    self.events.links.forget(id);
                    self.events.inbox.forget(id);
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
            result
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

impl Shared {
    /// ISE8838e: an Agent's Attempt ended, so each Terminal it owns closes with it, unless the
    /// user typed into that one within `IDLE_END_AFTER`.
    async fn close_owned_unless_typed(&self, id: &str) {
        let now = tokio::time::Instant::now();
        for terminal in self.terminals.list().await {
            if terminal.owner.as_deref() != Some(id) || !terminal.running {
                continue;
            }
            let typed = self
                .terminals
                .last_user_input(&terminal.id)
                .is_some_and(|at| now.duration_since(at) < crate::jobs::IDLE_END_AFTER);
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
    /// ISE8838a: stop a reported idle Job's program; its End cause is `idle`.
    Idle,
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
mod tests {
    use std::sync::Arc;

    use contracts::EventData;
    use contracts::terminal::{ExitedEvent, SpawnParams, TitleEvent};
    use rpc::Bus;

    use terminal::Terminals;
    use tokio::sync::broadcast;
    use tokio::sync::broadcast::error::TryRecvError;

    use tokio::time::Instant;

    use crate::tests::*;
    /// A lag skips the events it dropped, but must not end the wait on its own: only
    /// `TerminalExited` may. With capacity 1, every send before a read overwrites the one before
    /// it, so the receiver sees exactly one `Lagged`, then the last message sent.
    #[tokio::test]
    async fn wait_for_exit_keeps_waiting_past_a_lag() {
        let (tx, mut rx) = broadcast::channel(1);
        tx.send(Arc::new(EventData::TerminalTitle(TitleEvent {
            id: "1".into(),
            title: "a".into(),
        })))
        .unwrap();
        tx.send(Arc::new(EventData::TerminalTitle(TitleEvent {
            id: "1".into(),
            title: "b".into(),
        })))
        .unwrap();
        tx.send(Arc::new(EventData::TerminalExited(ExitedEvent {
            id: "1".into(),
            code: Some(0),
        })))
        .unwrap();

        crate::ending::wait_for_exit(&mut rx).await;

        // Had the lag ended the wait instead of being skipped past, `TerminalExited` would still
        // be sitting unread here.
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }
    /// An ordinary event (a title change, say output) must not end the wait on its own: only
    /// `TerminalExited` may. A large capacity means both sends land without a lag, so a mutant
    /// that returns on any `Ok(_)` would stop at the title and leave `TerminalExited` unread.
    #[tokio::test]
    async fn wait_for_exit_keeps_waiting_past_an_ordinary_event() {
        let (tx, mut rx) = broadcast::channel(8);
        tx.send(Arc::new(EventData::TerminalTitle(TitleEvent {
            id: "1".into(),
            title: "a".into(),
        })))
        .unwrap();
        tx.send(Arc::new(EventData::TerminalExited(ExitedEvent {
            id: "1".into(),
            code: Some(0),
        })))
        .unwrap();

        crate::ending::wait_for_exit(&mut rx).await;

        // Had the title event ended the wait, `TerminalExited` would still be sitting unread here.
        assert!(matches!(rx.try_recv(), Err(TryRecvError::Empty)));
    }
    /// A kill that fails must return its error at once, not wait for an exit event from a program
    /// the kill never touched: a real Terminal that ignores its exit keys proves the wait after the
    /// kill is skipped, since it would otherwise run out `KILL_WAIT_BOUND` before returning. The
    /// program reads raw, so the exit keys are input to it and not a signal.
    #[tokio::test]
    async fn kill_or_already_gone_returns_a_failed_kills_error_without_waiting() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let spawned = spawn_raw(&terminals, dir.path(), "sleep 30").await;
        // The core starts on real time; only the waits after it run on the paused clock.
        tokio::time::pause();
        let began = Instant::now();

        let err = crate::ending::kill_or_already_gone(&FailingKill, &terminals, &spawned.id)
            .await
            .unwrap_err();

        assert_eq!(err.code, rpc::code::INTERNAL);
        assert!(began.elapsed() < crate::CLEAN_EXIT_BOUND + crate::KILL_WAIT_BOUND / 2);
    }

    /// What a kill finds of the program's input when it is asked to kill.
    struct RecordedKill(std::path::PathBuf, std::sync::Mutex<Vec<Vec<u8>>>);

    #[async_trait::async_trait]
    impl crate::KillsTerminals for RecordedKill {
        async fn kill(&self, _id: &str) -> Result<(), rpc::RpcError> {
            // The core's connection tasks write after `Terminals::write` returns, so each wait
            // yields to them on the one thread the paused clock runs on.
            for _ in 0..100 {
                let seen = std::fs::read(&self.0).unwrap_or_default();
                if seen.len() >= crate::claude_code::EXIT_PRESSES {
                    break;
                }
                std::thread::sleep(std::time::Duration::from_millis(20));
                tokio::task::yield_now().await;
            }
            self.1
                .lock()
                .unwrap()
                .push(std::fs::read(&self.0).unwrap_or_default());
            Ok(())
        }
    }

    /// Spawn `script` once its terminal reads raw, so `^C` reaches it as input, not as SIGINT.
    async fn spawn_raw(
        terminals: &Terminals,
        dir: &std::path::Path,
        script: &str,
    ) -> terminal::Spawned {
        let ready = dir.join("ready");
        let spawned = terminals
            .spawn(SpawnParams {
                cwd: dir.to_string_lossy().into_owned(),
                command: Some(vec![
                    "sh".into(),
                    "-c".into(),
                    format!("stty raw -echo; touch {}; {script}", ready.display()),
                ]),
                env: Default::default(),
                unset: Vec::new(),
                cols: 80,
                rows: 24,
                machine: None,
            })
            .await
            .unwrap();
        while !ready.exists() {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        spawned
    }

    /// A7: stopping an Agent whose Claude Code exits on its exit keys types them into its
    /// Terminal and sends no signal, so Claude Code counts the end as a clean one.
    #[tokio::test]
    async fn a7_stop_types_claude_codes_exit_keys_and_sends_no_kill() {
        let dir = tempfile::tempdir().unwrap();
        let typed = dir.path().join("typed");
        let (arrived, parked) = tokio::sync::oneshot::channel();
        let arrived = Arc::new(std::sync::Mutex::new(Some(arrived)));
        let (release, released) = tokio::sync::mpsc::channel(1);
        let released = Arc::new(tokio::sync::Mutex::new(released));
        let terminals = Arc::new(
            Terminals::open(dir.path(), Bus::new())
                .unwrap()
                .with_exit_hold(move || {
                    let arrived = Arc::clone(&arrived);
                    let released = Arc::clone(&released);
                    async move {
                        arrived.lock().unwrap().take().unwrap().send(()).unwrap();
                        released.lock().await.recv().await.unwrap();
                    }
                }),
        );
        let spawned = spawn_raw(
            &terminals,
            dir.path(),
            &format!("head -c 3 > {}", typed.display()),
        )
        .await;
        let kill = Arc::new(RecordedKill(typed.clone(), Default::default()));
        let mut stopping = {
            let terminals = Arc::clone(&terminals);
            let kill = Arc::clone(&kill);
            let id = spawned.id.clone();
            tokio::spawn(async move {
                crate::ending::kill_or_already_gone(&*kill, &terminals, &id).await
            })
        };
        parked.await.unwrap();
        // Hold Terminal publication after process exit: cleanup must still await its event.
        let premature = tokio::time::timeout(crate::KILL_WAIT_BOUND / 2, &mut stopping).await;
        release.try_send(()).unwrap();
        assert!(premature.is_err(), "stop returned before Terminal exit");
        stopping.await.unwrap().unwrap();

        assert!(
            !terminals
                .list()
                .await
                .iter()
                .any(|t| t.id == spawned.id && t.running)
        );
        assert_eq!(std::fs::read(&typed).unwrap(), b"\x03\x03\x03");
        assert!(kill.1.lock().unwrap().is_empty(), "no kill was needed");
    }

    /// A7: a Claude Code that ignores its exit keys is killed once `CLEAN_EXIT_BOUND` has passed,
    /// after all three keys were typed, and the failure is reported on stderr.
    #[tokio::test]
    async fn a7_stop_kills_a_claude_code_that_ignores_its_exit_keys_after_the_bound() {
        let dir = tempfile::tempdir().unwrap();
        let typed = dir.path().join("typed");
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let spawned = spawn_raw(
            &terminals,
            dir.path(),
            &format!("cat > {}", typed.display()),
        )
        .await;
        let kill = RecordedKill(typed, Default::default());
        tokio::time::pause();
        let began = Instant::now();

        crate::ending::kill_or_already_gone(&kill, &terminals, &spawned.id)
            .await
            .unwrap();

        assert!(began.elapsed() >= crate::CLEAN_EXIT_BOUND);
        assert_eq!(*kill.1.lock().unwrap(), vec![b"\x03\x03\x03".to_vec()]);
    }

    #[tokio::test]
    async fn dl11566e_a_stop_under_poll_load_replies_within_its_bound() {
        let dir = tempfile::tempdir().unwrap();
        let terminals = Terminals::open(dir.path(), Bus::new()).unwrap();
        let typed = dir.path().join("typed");
        let script = format!("cat > {}", typed.display());
        let spawned = spawn_raw(&terminals, dir.path(), &script).await;
        let kill = RecordedKill(typed, Default::default());
        let (started, running) = std::sync::mpsc::channel();
        let polls: Vec<_> = (0..20)
            .map(|_| {
                let started = started.clone();
                crate::lane::thread("test", move || {
                    let mut poll = rpc::busy::command("cat");
                    poll.stdin(std::process::Stdio::piped());
                    rpc::busy::counted(&mut poll, |poll| {
                        let mut child = poll.spawn().unwrap();
                        started.send(child.stdin.take().unwrap()).unwrap();
                        child.wait().unwrap()
                    })
                })
                .unwrap()
            })
            .collect();
        let inputs: Vec<_> = running.iter().take(20).collect();
        tokio::time::pause();
        let began = Instant::now();

        crate::ending::kill_or_already_gone(&kill, &terminals, &spawned.id)
            .await
            .unwrap();

        let took = began.elapsed();
        assert!(
            polls.iter().all(|poll| !poll.is_finished()),
            "the polls still run"
        );
        drop(inputs);
        for poll in polls {
            poll.join().unwrap();
        }
        let bound = crate::CLEAN_EXIT_BOUND + crate::KILL_WAIT_BOUND;
        assert!(took >= crate::CLEAN_EXIT_BOUND, "the program ignored it");
        assert!(
            took <= bound + std::time::Duration::from_secs(1),
            "{took:?}"
        );
    }
}
