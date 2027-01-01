use super::*;
use crate::core::here;

impl Shared {
    /// A16, A32, AF8717a: stop the Agent and delete its node; its work is saved before its
    /// folder goes, so no removal refuses for unlanded work.
    pub(super) async fn remove(self: &Arc<Self>, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.end_with(actor, id, Ending::Remove, RailPublication::Immediate)
            .await
    }

    /// A34/U4461: stop the Door, judge descendants, then remove the chosen contents atomically.
    /// Scope `this` lifts unfinished work; `all` stops descendants and keeps nothing.
    pub(super) async fn remove_workstream(
        self: &Arc<Self>,
        actor: Actor,
        id: &str,
        scope: RemoveScope,
    ) -> Result<Removal, RpcError> {
        self.remove_workstream_with(actor, id, scope, |_, _| Ok(()))
            .await
            .map(|(r, ())| r)
    }

    pub(super) async fn remove_workstream_with<T: Send + 'static>(
        self: &Arc<Self>,
        actor: Actor,
        id: &str,
        scope: RemoveScope,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, T), RpcError> {
        let _lifecycle = self.door_lifecycle.write().await;
        let door = {
            let target = id.to_owned();
            self.on_state(here!(), move |state| {
                state.rail().node(crate::rail::agent_id(&target)?)
            })
            .await?
        };
        let mut stopped_live = false;
        let result = async {
            self.end_with(
                actor.clone(),
                id,
                Ending::StopForRemoval,
                RailPublication::Coordinator,
            )
            .await?;
            stopped_live = door.terminal_id().is_some();
            let tree = self.tree()?;
            let mut below = Vec::new();
            collect_below(&tree, id, &mut below);
            let mut judged = Vec::new();
            for node in below.into_iter().filter(|n| n.kind() == NodeKind::Agent) {
                let reason = if scope == RemoveScope::All {
                    None
                } else {
                    self.keep_reason(&node, false).await?
                };
                judged.push((node, reason));
            }
            // D9: overlap finite exit waits so sixteen removable Agents do not exceed
            // the App bound. Drain every accepted stop even when another stop fails;
            // returning early would abandon its closing slot and race a removal retry.
            let mut stops = tokio::task::JoinSet::new();
            for (node, reason) in &judged {
                if reason.is_none() {
                    let shared = Arc::clone(self);
                    let actor = actor.clone();
                    let id = node.id.clone();
                    stopped_live |= node.terminal_id().is_some();
                    stops.spawn(async move {
                        shared
                            .end_with(
                                actor,
                                &id,
                                Ending::StopForRemoval,
                                RailPublication::Coordinator,
                            )
                            .await
                    });
                }
            }
            let mut failure = None;
            while let Some(result) = stops.join_next().await {
                if let Err(err) = result.map_err(RpcError::internal).and_then(|r| r) {
                    failure.get_or_insert(err);
                }
            }
            if let Some(err) = failure {
                return Err(err);
            }
            // G5: rejudge after every stop completes, before any file or row changes.
            for (node, reason) in &mut judged {
                if scope == RemoveScope::This && reason.is_none() {
                    *reason = self.keep_reason(node, false).await?;
                }
            }
            let mut removal = Removal::default();
            let mut worktrees = Vec::new();
            for (node, reason) in &judged {
                if let Some(reason) = reason {
                    removal.kept.push(kept_agent(node, *reason));
                } else {
                    removal.removed.push(RemovedItem {
                        id: node.id.clone(),
                        kind: RemovalKind::Agent,
                        name: node.name.clone(),
                    });
                    if let Some(worktree) = self.worktree_of(&node.id)? {
                        worktrees.push(worktree);
                    }
                }
            }
            if door.parent.is_none() && !removal.kept.is_empty() {
                return Err(RpcError::conflict(
                    "Workstream still holds unfinished Agents and has no Workstream to hold them",
                ));
            }
            if let Some(worktree) = self.worktree_of(&door.id)? {
                worktrees.push(worktree);
            }
            let git = self.git.bounded();
            let project = self.project_dir.clone();
            let id_owned = id.to_owned();
            let mut undo = {
                let (git, project) = (git.clone(), project.clone());
                crate::lane::unlaned()
                    .joined(move || git.prepare_removal(&project, &worktrees))
                    .await
                    .map_err(RpcError::internal)??
            };
            let judged = Arc::new(judged);
            let door = Arc::new(door);
            self.on_state(here!(), {
                let (id, judged, door) = (id_owned.clone(), Arc::clone(&judged), Arc::clone(&door));
                move |state| {
                    let mut rail = state.rail();
                    let mut runs = state.runs();
                    recheck_judged(&mut rail, &mut runs, &id, &judged, &door)
                }
            })
            .await?;
            let undo = {
                let (git, project) = (git.clone(), project.clone());
                crate::lane::unlaned()
                    .joined(move || undo.remove(&git, &project).map(|()| undo))
                    .await
                    .map_err(RpcError::internal)??
            };
            let committed = self
                .on_state(here!(), {
                    let id = id_owned.clone();
                    move |state| -> Result<Result<(Removal, T), RpcError>, RpcError> {
                        let shared = state.shared();
                        let mut rail = state.rail();
                        let mut runs = state.runs();
                        if let Err(err) = recheck_judged(&mut rail, &mut runs, &id, &judged, &door)
                        {
                            return Ok(Err(err));
                        }
                        let result = rail.remove_workstream(
                            crate::rail::agent_id(&id)?,
                            &mut removal,
                            None,
                            |db, removal| -> Result<_, RpcError> { apply(db, removal) },
                        );
                        match result {
                            Ok(out) => {
                                for item in &removal.removed {
                                    if item.kind == RemovalKind::Agent {
                                        shared.events.inbox.forget(&item.id);
                                        rail.feedback_forget_agent(&item.id)?;
                                        runs.forget(&item.id);
                                    }
                                }
                                shared.events.inbox.forget(&id);
                                rail.feedback_forget_agent(&id)?;
                                runs.forget(&id);
                                Ok(Ok((removal, out)))
                            }
                            Err(err) => Ok(Err(err.into())),
                        }
                    }
                })
                .await?;
            let (removal, out) = match committed {
                Ok(done) => done,
                Err(err) => {
                    crate::lane::unlaned()
                        .joined(move || undo.restore(&git.bounded(), &project))
                        .await
                        .map_err(RpcError::internal)??;
                    return Err(err);
                }
            };
            for item in &removal.removed {
                if item.kind == RemovalKind::Agent {
                    report_undo(
                        "close the node's Terminals",
                        self.terminals.close_owned_by(&item.id).await,
                    );
                }
            }
            report_undo(
                "close the Workstream's Terminals",
                self.terminals.close_owned_by(id).await,
            );
            self.bus.emit(actor.clone(), EventData::RailChanged);
            Ok((removal, out))
        }
        .await;
        // G5 permits a stopped Door to remain after failure. A22 still requires the App
        // to refetch its now-resumable node; this announces no deletion or Home change.
        if result.is_err() && stopped_live {
            self.bus.emit(actor, EventData::RailChanged);
        }
        result
    }

    /// A34: why Agent `node` stays when its Workstream goes; `None` when it goes with it.
    pub(super) async fn keep_reason(
        &self,
        node: &RailNode,
        moving: bool,
    ) -> Result<Option<KeptReason>, RpcError> {
        let finished = moving
            || node
                .status()
                .is_some_and(|s| matches!(s.kind, Kind::Done | Kind::Error));
        if !finished {
            return Ok(Some(KeptReason::Running));
        }
        let Some(worktree) = self.worktree_of(&node.id)? else {
            return Ok(None);
        };
        let (git, project) = self
            .git
            .bounded()
            .at(worktree.location.as_ref(), &self.project_dir);
        let (dirty, ahead) = crate::lane::unlaned()
            .joined(move || git.unlanded(&project, &worktree))
            .await
            .map_err(RpcError::internal)??;
        Ok(if ahead != 0 {
            Some(KeptReason::Ahead)
        } else if dirty != 0 {
            Some(KeptReason::Dirty)
        } else {
            None
        })
    }
}

impl Agents {
    /// H11: Steer Agent `id` with `text`. The one function that writes a prompt to a Terminal;
    /// `agent.prompt` and the mailbox series' in-process delivery both call it.
    /// A32: stop the Agent `id` and take it off the Rail; its Worktree and branch stay.
    pub async fn retire(&self, actor: Actor, id: &str) -> Result<(), RpcError> {
        self.shared.retire(actor, id).await
    }

    /// A34: extend the Project removal transaction. `apply` returns a file
    /// rollback guard, which is dropped on any later failure and returned only after commit.
    pub async fn remove_workstream_with<T: Send + 'static>(
        &self,
        actor: Actor,
        id: &str,
        scope: RemoveScope,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, T), RpcError> {
        self.shared.guard_reach_on_core(&actor, id, false).await?;
        let removed = self
            .shared
            .remove_workstream_with(actor, id, scope, apply)
            .await;
        if removed.is_err() {
            let _ = self.shared.refreshed_tree();
        }
        removed
    }
}

/// The nodes under `id` at any depth, each parent before its children.
pub(super) fn collect_below(tree: &[RailNode], id: &str, out: &mut Vec<RailNode>) {
    let mut seen = std::collections::HashSet::from([id]);
    collect_unseen(tree, id, out, &mut seen);
}

fn collect_unseen<'a>(
    tree: &'a [RailNode],
    id: &str,
    out: &mut Vec<RailNode>,
    seen: &mut std::collections::HashSet<&'a str>,
) {
    let mut children: Vec<&RailNode> = tree
        .iter()
        .filter(|n| n.parent.as_deref() == Some(id))
        .collect();
    children.sort_by_key(|n| n.order);
    for child in children {
        if seen.insert(&child.id) {
            out.push(child.clone());
            collect_unseen(tree, &child.id, out, seen);
        }
    }
}

pub(super) fn kept_agent(node: &RailNode, reason: KeptReason) -> KeptItem {
    KeptItem {
        id: node.id.clone(),
        kind: RemovalKind::Agent,
        name: node.name.clone(),
        reason,
    }
}

impl Agents {
    /// RM9142d: delete the folders removals set aside and a stopped Daemon did not finish
    /// deleting. Call once at the Daemon's start; it runs on a thread of its own.
    pub fn delete_leftover_worktrees(&self) {
        let (git, project) = (self.shared.git.clone(), self.shared.project_dir.clone());
        tokio::spawn(async move {
            let _ = crate::lane::unlaned()
                .joined(move || {
                    for failure in git.delete_leftovers(&project) {
                        log::warn!("agents: could not delete a set-aside folder: {failure}");
                    }
                })
                .await;
        });
    }

    /// Read the retained operation after an uncertain reply, without repeating removal.
    pub async fn rail_deletion(
        &self,
        actor: &Actor,
        operation: &str,
    ) -> Result<Option<Removal>, RpcError> {
        let (actor, operation) = (actor.clone(), operation.to_owned());
        self.shared
            .on_state(here!(), move |state| {
                Ok(state.rail().deletion(&actor, &operation)?)
            })
            .await
    }

    pub async fn unfinished_removals(&self) -> Result<Vec<Deferred>, RpcError> {
        let shared = Arc::clone(&self.shared);
        let pending = shared
            .on_state(here!(), |state| Ok::<_, RpcError>(state.rail().pending()?))
            .await?;
        let mut out: Vec<Deferred> = Vec::new();
        for (operation, id, terminal, worktree) in pending {
            let end = DeferredEnd {
                id,
                terminal,
                worktree,
                closing: false,
            };
            match out.iter_mut().find(|d| d.operation == operation) {
                Some(found) => found.ends.push(end),
                None => out.push(Deferred {
                    shared: Arc::clone(&self.shared),
                    operation,
                    ends: vec![end],
                }),
            }
        }
        Ok(out)
    }

    /// Retain one captured selection in the existing graph transaction; this never starts or stops programs.
    pub async fn remove_reversible_with<T: Send + 'static>(
        &self,
        actor: Actor,
        ids: Vec<String>,
        operation: &str,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, T), RpcError> {
        self.retain_with(actor, ids, operation, false, false, apply)
            .await
            .map(|(removal, out, _)| (removal, out))
    }

    /// IA8643d, IA8643e: retain the selection's removal now, whatever runs or holds a Worktree
    /// in it, and hand back what remains to stop and delete. The caller replies, then runs
    /// `Deferred::finish`.
    pub async fn remove_deferred_with<T: Send + 'static>(
        &self,
        actor: Actor,
        ids: Vec<String>,
        operation: &str,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, T, Deferred), RpcError> {
        let (removal, out, ends) = self
            .retain_with(actor, ids, operation, false, true, apply)
            .await?;
        Ok((
            removal,
            out,
            Deferred {
                shared: Arc::clone(&self.shared),
                operation: operation.to_owned(),
                ends,
            },
        ))
    }

    pub(super) async fn retain_with<T: Send + 'static>(
        &self,
        actor: Actor,
        ids: Vec<String>,
        operation: &str,
        keeps_worktree: bool,
        deferred: bool,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, T, Vec<DeferredEnd>), RpcError> {
        let shared = &self.shared;
        let _lifecycle = shared.door_lifecycle.write().await;
        let id = ids
            .first()
            .ok_or_else(|| RpcError::new(rpc::code::INVALID_PARAMS, "empty Rail selection"))?;
        for target in &ids {
            shared.guard_reach(&actor, target, false)?;
        }
        let moving = deferred && operation.starts_with(MOVED_OPERATION);
        let tree = shared.refreshed_tree()?;
        let mut removal = Removal {
            selection: if ids.len() > 1 {
                ids.clone()
            } else {
                Vec::new()
            },
            ..Removal::default()
        };
        for target in &ids {
            let node = tree
                .iter()
                .find(|n| n.id == *target)
                .ok_or_else(|| RpcError::not_found("Rail node"))?;
            if ids.len() > 1 {
                removal.removed.push(RemovedItem {
                    id: node.id.clone(),
                    kind: RemovalKind::Agent,
                    name: node.name.clone(),
                });
            }
            let mut below = Vec::new();
            collect_below(&tree, target, &mut below);
            if node.kind() == NodeKind::Workstream {
                for child in below.iter().filter(|n| n.kind() == NodeKind::Agent) {
                    if let Some(reason) = shared.keep_reason(child, moving).await? {
                        removal.kept.push(kept_agent(child, reason));
                    } else {
                        removal.removed.push(RemovedItem {
                            id: child.id.clone(),
                            kind: RemovalKind::Agent,
                            name: child.name.clone(),
                        });
                    }
                }
            } else {
                for child in tree.iter().filter(|n| n.parent.as_deref() == Some(target)) {
                    removal.kept.push(kept_agent(child, KeptReason::Running));
                }
            }
        }
        let mut seen = std::collections::HashSet::new();
        removal.removed.retain(|item| seen.insert(item.id.clone()));
        seen.clear();
        removal.kept.retain(|item| {
            !removal.removed.iter().any(|removed| removed.id == item.id)
                && seen.insert(item.id.clone())
        });
        let shared = Arc::clone(shared);
        let id = id.to_owned();
        let operation = operation.to_owned();
        let listed = shared.terminals.list().await;
        shared.on_state(here!(), move |state| {
            let shared = state.shared();
            let mut rail = state.rail();
            // A node moved, born or launched during judgement is not consent to remove it.
            let now = rail.tree()?;
            if now.len()!=tree.len() || now.iter().zip(&tree).any(|(a,b)| a.id!=b.id || a.parent!=b.parent || a.order!=b.order || a.attempt()!=b.attempt() || a.worktree()!=b.worktree()) {
                return Err(RpcError::conflict("Rail changed during removal judgement"));
            }
            let mut runs = state.runs();
            let selected = |n: &&RailNode| n.id == id || removal.removed.iter().any(|i| i.kind==RemovalKind::Agent && i.id==n.id);
            let mut ends = Vec::new();
            for node in tree.iter().filter(selected) {
                if deferred {
                    let worktree = match rail.worktree_of(node) {
                        Ok(worktree) => worktree,
                        Err(err) => {
                            release_all(state, &ends);
                            return Err(err.into());
                        }
                    };
                    match runs.slot_mut(&node.id) {
                        Some(Slot::Running(run)) if !run.ended() => {
                            if !run.begin_closing() {
                                release_all(state, &ends);
                                return Err(RpcError::conflict(format!("{} is stopping", node.id)));
                            }
                            ends.push(DeferredEnd {
                                id: node.id.clone(),
                                terminal: Some(run.terminal_id().to_owned()),
                                worktree,
                                closing: true,
                            });
                            continue;
                        }
                        Some(Slot::Running(run)) if run.closing() => {
                            release_all(state, &ends);
                            return Err(RpcError::conflict(format!("{} is stopping", node.id)));
                        }
                        Some(Slot::Running(_)) | None => {}
                        Some(_) => {
                            release_all(state, &ends);
                            return Err(RpcError::conflict(format!("{} is changing", node.id)));
                        }
                    }
                    ends.push(DeferredEnd {
                        id: node.id.clone(),
                        terminal: node.terminal_id(),
                        worktree,
                        closing: false,
                    });
                    continue;
                }
                if (node.worktree().is_some() && !keeps_worktree)
                    || runs.slot(&node.id).is_some_and(|slot| !matches!(slot, Slot::Running(run) if run.ended() && !run.closing()))
                    || listed.iter().any(|t| t.running && (t.owner.as_deref()==Some(&node.id) || node.terminal_id().as_ref()==Some(&t.id))) {
                    return Err(RpcError::conflict("removing this item would stop a running process or delete its folder; remove it from the Rail instead"));
                }
            }
            drop(runs);
            let pending: Vec<_> = ends.iter().map(|e| (e.id.clone(), e.terminal.clone(), e.worktree.clone())).collect();
            let recorded = operation.clone();
            let apply = move |tx: &rusqlite::Transaction, removal: &mut Removal| -> Result<T, RpcError> {
                let out = apply(tx, removal)?;
                crate::rail::Rail::record_pending(tx, &recorded, &pending).map_err(RpcError::internal)?;
                Ok(out)
            };
            let out=match rail.remove_workstream(crate::rail::agent_id(&id)?,&mut removal,Some((&actor,&operation)),apply) {
                Ok(out) => out,
                Err(err) => {
                    release_all(state, &ends);
                    return Err(err.into());
                }
            };
            let result=(removal,out,ends);
            // Ended run facts stay in their existing holder so undo recovers their Status.
            // They own no live process, and cannot be addressed while their Rail row is absent.
            shared.bus.emit(actor, EventData::RailChanged);
            Ok(result)
        }).await
    }
}

fn recheck_judged(
    rail: &mut crate::rail::Rail,
    runs: &mut crate::rail_view::RunsGuard<'_>,
    id: &str,
    judged: &[(RailNode, Option<KeptReason>)],
    door: &RailNode,
) -> Result<(), RpcError> {
    let current = rail.tree()?;
    let mut current_below = Vec::new();
    collect_below(&current, id, &mut current_below);
    let expected: Vec<_> = judged.iter().map(|(n, _)| &n.id).collect();
    let actual: Vec<_> = current_below
        .iter()
        .filter(|n| n.kind() == NodeKind::Agent)
        .map(|n| &n.id)
        .collect();
    if expected != actual {
        return Err(RpcError::conflict(
            "Workstream changed during removal judgement",
        ));
    }
    let current_door = current
        .iter()
        .find(|n| n.id == id)
        .ok_or_else(|| RpcError::not_found("Workstream changed during removal judgement"))?;
    if current_door.worktree() != door.worktree()
        || current_door.attempt() != door.attempt()
        || runs
            .slot(id)
            .is_some_and(|slot| !matches!(slot, Slot::Running(r) if r.ended()))
    {
        return Err(RpcError::conflict("Door changed during removal judgement"));
    }
    for (node, reason) in judged {
        let unchanged = current.iter().any(|n| {
            n.id == node.id
                && n.parent == node.parent
                && n.worktree() == node.worktree()
                && n.attempt() == node.attempt()
        });
        if !unchanged
            || (reason.is_none()
                && runs
                    .slot(&node.id)
                    .is_some_and(|slot| !matches!(slot, Slot::Running(r) if r.ended())))
        {
            return Err(RpcError::conflict("Agent changed during removal judgement"));
        }
    }
    Ok(())
}

pub const MOVED_OPERATION: &str = "moved";

fn release_all(state: &crate::core::State<'_>, ends: &[DeferredEnd]) {
    for end in ends.iter().filter(|e| e.closing) {
        state.release_closing(&end.id, false);
    }
}

/// RM9142a: one Agent whose end failed, the step that failed and its error.
#[derive(Debug)]
pub struct EndFailure {
    pub id: String,
    pub step: contracts::RemovalStep,
    pub error: RpcError,
}

#[derive(Clone)]
pub(super) struct DeferredEnd {
    id: String,
    terminal: Option<String>,
    worktree: Option<worktree::Worktree>,
    closing: bool,
}

/// IA8643d, IA8643e: the stops and Worktree deletions a removal left for after its reply.
pub struct Deferred {
    shared: Arc<Shared>,
    operation: String,
    ends: Vec<DeferredEnd>,
}

impl Deferred {
    pub fn operation(&self) -> &str {
        &self.operation
    }

    pub async fn finish(&mut self) -> Result<(), Vec<EndFailure>> {
        let mut ends = tokio::task::JoinSet::new();
        let mut failures = Vec::new();
        let mut unfinished = Vec::new();
        for end in std::mem::take(&mut self.ends) {
            let shared = Arc::clone(&self.shared);
            let operation = self.operation.clone();
            unfinished.push(end.clone());
            ends.spawn(async move {
                let id = end.id.clone();
                let target = (operation.clone(), id.clone());
                let waiting = shared
                    .on_state(here!(), move |state| {
                        state.rail().pending_kept(&target.0, &target.1)
                    })
                    .await;
                if !waiting.unwrap_or(true) {
                    return (id, Ok(()));
                }
                let done = shared.finish_deferred(end).await;
                if done.is_ok() {
                    let target = (operation, id.clone());
                    let _ = shared
                        .on_state(here!(), move |state| {
                            state.rail().finish_pending(&target.0, &target.1)
                        })
                        .await;
                }
                (id, done)
            });
        }
        while let Some(result) = ends.join_next().await {
            match result {
                Ok((id, Err((step, error)))) => failures.push(EndFailure { id, step, error }),
                Ok((id, Ok(()))) => unfinished.retain(|end| end.id != id),
                Err(err) => failures.push(EndFailure {
                    id: String::new(),
                    step: contracts::RemovalStep::Delete,
                    error: RpcError::internal(err),
                }),
            }
        }
        self.ends = unfinished;
        if failures.is_empty() {
            return Ok(());
        }
        Err(failures)
    }
}

impl Shared {
    async fn finish_deferred(
        self: &Arc<Self>,
        end: DeferredEnd,
    ) -> Result<(), (contracts::RemovalStep, RpcError)> {
        use contracts::RemovalStep;
        if let Some(terminal) = &end.terminal {
            crate::ending::stop_until_gone(&*self.ending.kill, &self.terminals, terminal)
                .await
                .map_err(|err| (RemovalStep::Stop, err))?;
        }
        if let Some(worktree) = end.worktree {
            // RM9142c: the reply has gone; this work has the unwatched budget.
            let (git, project) = self
                .git
                .unwatched()
                .at(worktree.location.as_ref(), &self.project_dir);
            // SF8922a: another Agent may have taken the folder since the last refresh.
            let target = end.id.clone();
            self.on_state(here!(), move |state| state.refresh_occupied(&target))
                .await;
            // AF8717b: the work is saved before the directory is set aside.
            let saved = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let seen = Arc::clone(&saved);
            let aside = crate::lane::unlaned()
                .joined(move || git.remove_aside_tracked(&project, &worktree, false, &seen))
                .await
                .map_err(RpcError::internal)
                .and_then(|r| r)
                .map_err(|err| {
                    let step = if saved.load(std::sync::atomic::Ordering::Relaxed) {
                        RemovalStep::Delete
                    } else {
                        RemovalStep::Save
                    };
                    (step, err)
                })?;
            if let Some(aside) = aside {
                worktree::delete_aside_later(aside);
            }
        }
        let gone = end.id.clone();
        self.on_state(here!(), move |state| state.runs().forget(&gone))
            .await;
        self.events
            .servers
            .forget(&end.id, &self.rail_view.data_dir);
        self.events.inbox.forget(&end.id);
        report_undo(
            "close the node's Terminals",
            self.terminals.close_owned_by(&end.id).await,
        );
        Ok(())
    }
}

impl Agents {
    /// Restoration holds the same lifecycle and Rail locks as removal; the owner callback
    /// commits its Project transaction before Rail observers see the restored graph.
    pub async fn restore_reversible_with<T: Send + 'static>(
        &self,
        actor: Actor,
        apply: impl FnOnce() -> Result<(Removal, T), RpcError> + Send + 'static,
    ) -> Result<(Removal, T), RpcError> {
        let _lifecycle = self.shared.door_lifecycle.write().await;
        let shared = Arc::clone(&self.shared);
        shared
            .on_state(here!(), move |state| {
                let shared = state.shared();
                let applied = {
                    let _rail = state.rail();
                    apply()
                };
                let _ = shared.refreshed_tree();
                let result = applied?;
                shared.bus.emit(actor, EventData::RailChanged);
                Ok(result)
            })
            .await
    }

    /// AF8717c: the Worktrees of the Agents under a restored node (the node itself included) are
    /// made again at their recorded paths from their saved work.
    pub async fn remake_worktrees(&self, root: &str) -> Result<(), RpcError> {
        let (git, project) = (self.shared.git.bounded(), self.shared.project_dir.clone());
        let nodes = self
            .shared
            .on_state(here!(), |state| state.rail().tree())
            .await?;
        let mut under = vec![root.to_owned()];
        loop {
            let more: Vec<_> = nodes
                .iter()
                .filter(|node| {
                    !under.contains(&node.id)
                        && node.parent.as_ref().is_some_and(|p| under.contains(p))
                })
                .map(|node| node.id.clone())
                .collect();
            if more.is_empty() {
                break;
            }
            under.extend(more);
        }
        let folders = self
            .shared
            .on_state(here!(), move |state| {
                let rail = state.rail();
                nodes
                    .iter()
                    .filter(|node| under.contains(&node.id))
                    .filter_map(|node| rail.worktree_of(node).transpose())
                    .collect::<Result<Vec<_>, _>>()
            })
            .await?;
        crate::lane::unlaned()
            .joined(move || {
                folders.iter().try_for_each(|folder| {
                    let (git, project) = git.at(folder.location.as_ref(), &project);
                    git.make_again(&project, folder)
                })
            })
            .await
            .map_err(RpcError::internal)?
    }

    /// Participate in the owning Todo transaction; this starts no processes.
    pub fn restore_reversible_in(
        db: &rusqlite::Transaction,
        actor: &Actor,
        p: &contracts::agent::DeletionParams,
    ) -> Result<Removal, RpcError> {
        Ok(rail::Rail::restore_removal_in(db, actor, p)?)
    }
}

impl Agents {
    /// Redo only the retained boundary; this path never stops or launches a program.
    pub async fn redo_reversible_with<T: Send + 'static>(
        &self,
        actor: Actor,
        p: contracts::agent::RedoParams,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, Option<T>), RpcError> {
        let _lifecycle = self.shared.door_lifecycle.write().await;
        let listed = self.shared.terminals.list().await;
        let shared = Arc::clone(&self.shared);
        shared.on_state(here!(), move |state| {
            let shared = state.shared();
            let mut rail = state.rail();
            let source = rail.deletion(&actor,&p.source)?.ok_or_else(||RpcError::not_found("Rail removal"))?;
            if rail.deletion(&actor,&p.operation)?.is_none() {
                let id=&source.deletion.as_ref().ok_or_else(||RpcError::internal("retained operation has no deletion"))?.id;
                let tree=rail.tree()?;
                let runs=state.runs();
                for node in tree.iter().filter(|n|n.id==*id || source.removed.iter().any(|i|i.kind==RemovalKind::Agent && i.id==n.id)) {
                    if node.worktree().is_some() || runs.slot(&node.id).is_some_and(|s|!matches!(s,Slot::Running(r) if r.ended() && !r.closing())) || listed.iter().any(|t|t.running && (t.owner.as_deref()==Some(&node.id) || node.terminal_id().as_ref()==Some(&t.id))) {
                        return Err(RpcError::conflict("Redo would stop a program or discard a Worktree; confirm removal instead."));
                    }
                }
            }
            let result=rail.redo_removal(&actor,&p,apply)?;
            if result.1.is_some() {shared.bus.emit(actor,EventData::RailChanged);}
            Ok(result)
        }).await
    }

    /// Capture authoritative restored participant values before the owning transaction commits.
    pub fn acknowledge_restoration_in(
        db: &rusqlite::Connection,
        operation: &str,
    ) -> Result<(), RpcError> {
        Ok(rail::Rail::acknowledge_restoration_in(db, operation)?)
    }
}

#[cfg(test)]
mod tests;
