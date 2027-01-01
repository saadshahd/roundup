use super::*;
use crate::core::here;
use contracts::agent::{
    MovedConversation, MovedId, MovedNode, MovedPadName, MovedTodoId, RailMove, RailMoved,
};
use removal::collect_below;

fn plain(why: impl std::fmt::Display) -> RpcError {
    RpcError::new(rpc::code::INVALID_PARAMS, why.to_string())
}

impl Agents {
    pub async fn move_to_project(&self, id: &str) -> Result<RailMove, RpcError> {
        let _lifecycle = self.shared.door_lifecycle.read().await;
        let tree = self.shared.tree()?;
        let root = tree
            .iter()
            .find(|node| node.id == id)
            .ok_or_else(|| RpcError::not_found("Rail node"))?;
        if root.kind() == NodeKind::Extension {
            return Err(plain("A Mode moves with the Agent that started it."));
        }
        let mut below = Vec::new();
        collect_below(&tree, id, &mut below);
        let mut nodes = Vec::new();
        for node in std::iter::once(root.clone()).chain(below) {
            let mut moved = MovedNode {
                node: node.clone(),
                conversation: None,
                saved_work: false,
                role: None,
                spawner: None,
                spawn_prompt: None,
                pin: None,
            };
            if node.kind() == NodeKind::Agent {
                let wire = node.id.clone();
                let (role, spawner, spawn_prompt, pin, saved) = self
                    .shared
                    .on_state(here!(), move |state| -> Result<_, RpcError> {
                        let rail = state.rail();
                        let agent = rail::agent_id(&wire)?;
                        Ok((
                            rail.role(agent)?,
                            rail.spawner(agent)?,
                            rail.spawn_prompt(agent)?,
                            rail.pin(agent)?,
                            rail.conversation(agent)?,
                        ))
                    })
                    .await?;
                moved.role = role;
                moved.spawner = spawner;
                moved.spawn_prompt = spawn_prompt;
                moved.pin = pin;
                let claude = models::adapter(node.engine().as_deref()).ok()
                    == Some(models::Adapter::ClaudeCode);
                let written = match &saved {
                    Some((session, _)) if claude => self.launcher.has_transcript(session).await?,
                    _ => false,
                };
                if written
                    && let Some((session, records)) = self.saved_conversation(&node.id).await?
                {
                    let records = String::from_utf8(records)
                        .map_err(|_| plain("A conversation could not be read."))?;
                    let source = self
                        .launcher
                        .conversation_path(self.project_dir(), &session)?
                        .to_string_lossy()
                        .into_owned();
                    let wire = node.id.clone();
                    let yolo = self
                        .shared
                        .on_state(here!(), move |state| -> Result<_, RpcError> {
                            Ok(state.rail().conversation_yolo(rail::agent_id(&wire)?)?)
                        })
                        .await?;
                    moved.conversation = Some(MovedConversation {
                        session,
                        records,
                        source,
                        yolo,
                    });
                }
                if let Some(worktree) = self.shared.worktree_of(&node.id)? {
                    let (git, project) = self
                        .shared
                        .git
                        .bounded()
                        .at(worktree.location.as_ref(), self.project_dir());
                    moved.saved_work = crate::lane::unlaned()
                        .joined(move || git.save_work(&project, &worktree))
                        .await
                        .map_err(RpcError::internal)??;
                }
            }
            nodes.push(moved);
        }
        Ok(RailMove {
            from_dir: self.project_dir().to_string_lossy().into_owned(),
            nodes,
            todos: Vec::new(),
            pads: Vec::new(),
            stays: Vec::new(),
        })
    }

    pub async fn move_from_project(
        &self,
        actor: Actor,
        moved: RailMove,
        bring: impl AsyncFnOnce(&[MovedId]) -> Result<(Vec<MovedTodoId>, Vec<MovedPadName>), RpcError>,
    ) -> Result<RailMoved, RpcError> {
        let _lifecycle = self.shared.door_lifecycle.write().await;
        let mut made = Made::default();
        let result = match self.bring_nodes_in(&moved, &mut made).await {
            Ok(notes) => bring(&made.ids).await.map(|(todos, pads)| RailMoved {
                ids: made.ids.clone(),
                todos,
                pads,
                notes,
                stays: moved.stays.clone(),
            }),
            Err(error) => Err(error),
        };
        let result = match result {
            Ok(done) => Ok(done),
            Err(error) => {
                self.undo_moved_in(made).await;
                Err(error)
            }
        };
        self.shared
            .bus
            .emit(actor, contracts::EventData::RailChanged);
        result
    }

    async fn bring_nodes_in(
        &self,
        moved: &RailMove,
        made: &mut Made,
    ) -> Result<Vec<String>, RpcError> {
        let mut notes = Vec::new();
        let nodes = moved.nodes.clone();
        let mut ids = std::mem::take(&mut made.ids);
        let (ids, inserted) = self
            .shared
            .on_state(here!(), move |state| {
                let mut rail = state.rail();
                let result = (|| -> Result<(), RpcError> {
                    for item in &nodes {
                        let node = &item.node;
                        let parent = node.parent.as_ref().and_then(|old| {
                            ids.iter()
                                .find(|id| &id.from == old)
                                .map(|id| id.to.clone())
                        });
                        let attribution =
                            node.door().and_then(|door| door.start_attribution.clone());
                        let spawner = item.spawner.as_ref().map(|old| {
                            ids.iter()
                                .find(|id| &id.from == old)
                                .map_or_else(|| old.clone(), |id| id.to.clone())
                        });
                        let inserted = match node.kind() {
                            NodeKind::Agent => rail.insert_agent(rail::NewAgent {
                                name: &node.name,
                                parent: parent.as_deref(),
                                work: node.work().as_ref(),
                                start_attribution: attribution.as_ref(),
                                visibility: node.visibility,
                                spawn_prompt: item.spawn_prompt.as_deref(),
                                spawner: spawner.as_deref(),
                                role: item.role,
                                engine: node.engine().as_deref(),
                                model: node.model().as_deref(),
                                effort: node.effort().as_deref(),
                                route_reason: None,
                                mode_prompt: node.mode_prompt().as_deref(),
                                pin: item.pin.as_ref(),
                                machine: node.machine().as_deref(),
                            }),
                            kind => rail.insert_ordered(
                                kind,
                                &node.name,
                                parent.as_deref(),
                                None,
                                node.work().as_ref(),
                                attribution.as_ref(),
                            ),
                        }?;
                        ids.push(MovedId {
                            from: node.id.clone(),
                            to: inserted.id.clone(),
                        });
                        if let Some(status) = node.status() {
                            state
                                .shared()
                                .rail_view
                                .keep_status(&inserted.id, Some(status.clone()));
                        }
                    }

                    Ok(())
                })();
                (ids, result)
            })
            .await;
        made.ids = ids;
        inserted?;
        for item in &moved.nodes {
            if item.node.kind() == NodeKind::Agent {
                let to = made
                    .ids
                    .iter()
                    .find(|id| id.from == item.node.id)
                    .map(|id| id.to.clone())
                    .ok_or_else(|| RpcError::internal("moved node was not made"))?;
                self.bring_in_agent(moved, item, &to, made, &mut notes)
                    .await?;
            }
        }
        Ok(notes)
    }

    async fn bring_in_agent(
        &self,
        moved: &RailMove,
        item: &MovedNode,
        to: &str,
        made: &mut Made,
        notes: &mut Vec<String>,
    ) -> Result<(), RpcError> {
        let name = item.node.name.clone();
        let mut folder = self.project_dir().to_owned();
        if item.node.worktree().is_some() {
            match self.make_folder(moved, item, to, made).await {
                Ok((worktree, carried)) => {
                    folder.clone_from(&worktree.path);
                    let (wire, record, location) = (
                        to.to_owned(),
                        contracts::agent::Worktree {
                            path: worktree.path.to_string_lossy().into_owned(),
                            branch: worktree.branch.clone(),
                            base: worktree.base.clone(),
                            adopted: false,
                        },
                        worktree.location.clone(),
                    );
                    self.shared
                        .on_state(here!(), move |state| -> Result<_, RpcError> {
                            state.rail().set_worktree(
                                rail::agent_id(&wire)?,
                                &record,
                                location.as_ref(),
                            )?;
                            Ok(())
                        })
                        .await?;
                    if item.saved_work && !carried {
                        notes.push(format!(
                            "{name} starts in a new Worktree without its unsaved work: it does not fit this Project."
                        ));
                    }
                }
                Err(why) => notes.push(format!(
                    "{name} works in this Project's folder, not a Worktree: {}",
                    why.message
                )),
            }
        }
        if let Some(conversation) = &item.conversation {
            let placed = self
                .launcher
                .place_moved_conversation(
                    &folder,
                    &conversation.session,
                    conversation.records.as_bytes(),
                    std::path::Path::new(&conversation.source),
                )
                .map_err(|error| match error.code {
                    rpc::code::CONFLICT => plain(format!(
                        "{}'s conversation is already saved in another Project.",
                        item.node.name
                    )),
                    _ => error,
                })?;
            made.transcripts.push(placed);
            let (wire, session, yolo) = (
                to.to_owned(),
                conversation.session.clone(),
                conversation.yolo,
            );
            let folder = folder.to_string_lossy().into_owned();
            self.shared
                .on_state(here!(), move |state| -> Result<_, RpcError> {
                    let mut rail = state.rail();
                    let id = rail::agent_id(&wire)?;
                    rail.save_conversation(id, &session, &folder)?;
                    rail.save_conversation_yolo(id, yolo)?;
                    Ok(())
                })
                .await?;
        }
        Ok(())
    }

    async fn make_folder(
        &self,
        moved: &RailMove,
        item: &MovedNode,
        to: &str,
        made: &mut Made,
    ) -> Result<(worktree::Worktree, bool), RpcError> {
        if !self
            .shared
            .on_state(here!(), |state| state.rail().get_worktrees())
            .await?
            .on
        {
            return Err(plain("this Project keeps no Worktrees."));
        }
        let record = item
            .node
            .worktree()
            .ok_or_else(|| RpcError::internal("no Worktree"))?;
        if record.adopted {
            return Err(plain("its folder is your own."));
        }
        let old = worktree::Worktree::of(&item.node.id, &record, None);
        let (git, project) = (self.shared.git.bounded(), self.project_dir().to_owned());
        let (from, old_key, new_key) = (
            std::path::PathBuf::from(&moved.from_dir),
            old.agent_key(),
            to.to_owned(),
        );
        let wanted = item.saved_work;
        let made_one = crate::lane::unlaned()
            .joined(move || {
                let plan = git
                    .plan(&project, &new_key)
                    .map_err(|_| plain("this Project is not a git repository."))?;
                let worktree = plan.worktree;
                let mut carried = wanted && git.carry_saved(&project, &from, &old_key, &new_key)?;
                let mut result = git.make_again(&project, &worktree);
                if result.is_err() && carried {
                    git.drop_saved(&project, &new_key)?;
                    carried = false;
                    result = git.make_again(&project, &worktree);
                }
                result?;
                Ok::<_, RpcError>((worktree, carried))
            })
            .await
            .map_err(RpcError::internal)??;
        made.worktrees.push(made_one.0.clone());
        Ok(made_one)
    }

    async fn undo_moved_in(&self, made: Made) {
        let (git, project) = (self.shared.git.bounded(), self.project_dir().to_owned());
        let worktrees = made.worktrees;
        for transcript in &made.transcripts {
            if let Err(error) = std::fs::remove_file(transcript) {
                log::warn!("agents: could not undo a moved conversation: {error}");
            }
        }
        let _ = crate::lane::unlaned()
            .joined(move || {
                for worktree in worktrees {
                    let (git, project) = git.at(worktree.location.as_ref(), &project);
                    let _ = git.drop_saved(&project, &worktree.agent_key());
                    if let Err(error) = git.discard(&project, &worktree) {
                        log::warn!("agents: could not undo a moved Worktree: {error}");
                    }
                }
            })
            .await;
        let ids = made.ids;
        self.shared
            .on_state(here!(), move |state| {
                let mut rail = state.rail();
                for id in ids.iter().rev() {
                    state.shared().rail_view.keep_status(&id.to, None);
                    if let Ok(id) = rail::agent_id(&id.to)
                        && let Err(error) = rail.remove(id)
                    {
                        log::warn!("agents: could not undo a moved Rail row: {error}");
                    }
                }
            })
            .await;
    }
}

impl Agents {
    pub async fn claude_sessions_below(
        &self,
        ids: &[String],
    ) -> Result<Vec<(String, String, std::path::PathBuf)>, RpcError> {
        let ids = ids.to_vec();
        self.shared
            .on_state(here!(), move |state| {
                let tree = state.shared().tree()?;
                let mut nodes = Vec::new();
                for id in &ids {
                    nodes.extend(tree.iter().filter(|node| &node.id == id).cloned());
                    collect_below(&tree, id, &mut nodes);
                }
                let rail = state.rail();
                let mut sessions = Vec::new();
                for node in nodes {
                    let claude = models::adapter(node.engine().as_deref()).ok()
                        == Some(models::Adapter::ClaudeCode);
                    if node.kind() == NodeKind::Agent
                        && claude
                        && let Some((session, cwd)) =
                            rail.conversation(rail::agent_id(&node.id)?)?
                    {
                        sessions.push((node.id.clone(), session, std::path::PathBuf::from(cwd)));
                    }
                }
                Ok(sessions)
            })
            .await
    }

    pub async fn release_shared_copies(&self, sessions: Vec<(String, String, std::path::PathBuf)>) {
        let on_rail: Vec<String> = match self.shared.settled_tree() {
            Ok(tree) => tree.iter().map(|node| node.id.clone()).collect(),
            Err(error) => {
                log::warn!("agents: kept moved conversations' old copies: {error}");
                return;
            }
        };
        for (_, session, cwd) in sessions
            .into_iter()
            .filter(|(agent, _, _)| !on_rail.contains(agent))
        {
            if let Err(error) = self.launcher.release_copy(&cwd, &session).await {
                log::warn!("agents: could not give up a moved conversation's old copy: {error}");
            }
        }
    }
}

#[derive(Default)]
struct Made {
    ids: Vec<MovedId>,
    worktrees: Vec<worktree::Worktree>,
    transcripts: Vec<std::path::PathBuf>,
}

#[cfg(test)]
mod tests {
    use crate::store::tests::{owner_agents, shared_over_temp_dir};

    #[tokio::test]
    async fn rm9814i_a_removed_agents_copy_leaves_while_the_shown_rail_still_lists_it() {
        let (dir, _bus, shared) = shared_over_temp_dir(std::sync::Arc::new(|| 0));
        let agents = owner_agents(shared, dir.path());
        let id = agents
            .shared
            .rail()
            .insert_ordered(
                contracts::agent::NodeKind::Agent,
                "first",
                None,
                None,
                None,
                None,
            )
            .unwrap()
            .id
            .clone();
        let session = "00000000-0000-4000-8000-000000000006";
        let from = dir.path().join("from");
        let source = agents
            .launcher
            .save_for_test(&from, session, b"{}\n")
            .unwrap();
        let target = agents
            .launcher
            .place_moved_conversation(&dir.path().join("to"), session, b"{}\n", &source)
            .unwrap();
        agents.shared.refreshed_tree().unwrap();
        {
            let _busy = agents.shared.runs.lock().unwrap();
            let row = crate::rail::agent_id(&id).unwrap();
            agents.shared.rail().remove(row).unwrap();
        }
        assert!(agents.shared.tree().unwrap().iter().any(|n| n.id == id));

        agents
            .release_shared_copies(vec![(id, session.into(), from)])
            .await;

        assert!(!source.exists(), "the source kept its copy");
        assert!(target.is_file(), "the target lost its copy");
    }
}
