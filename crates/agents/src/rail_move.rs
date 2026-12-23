use super::*;
use contracts::agent::{
    MovedConversation, MovedId, MovedNode, MovedPadName, MovedTodoId, RailMove, RailMoved,
};
use removal::collect_below;

fn plain(why: impl std::fmt::Display) -> RpcError {
    RpcError::new(rpc::code::INVALID_PARAMS, why.to_string())
}

impl Agents {
    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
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
                {
                    let rail = self.shared.rail();
                    let agent = rail::agent_id(&node.id)?;
                    moved.role = rail.role(agent)?;
                    moved.spawner = rail.spawner(agent)?;
                    moved.spawn_prompt = rail.spawn_prompt(agent)?;
                    moved.pin = rail.pin(agent)?;
                }
                let saved = self.shared.rail().conversation(rail::agent_id(&node.id)?)?;
                let claude = models::adapter(node.engine().as_deref()).ok()
                    == Some(models::Adapter::ClaudeCode);
                let written = match &saved {
                    Some((session, _)) if claude => self.launcher.has_transcript(session).await?,
                    _ => false,
                };
                if written && let Some((session, records)) = self.saved_conversation(&node.id)? {
                    let records = String::from_utf8(records)
                        .map_err(|_| plain("A conversation could not be read."))?;
                    let source = self
                        .launcher
                        .conversation_path(self.project_dir(), &session)?
                        .to_string_lossy()
                        .into_owned();
                    let yolo = self
                        .shared
                        .rail()
                        .conversation_yolo(rail::agent_id(&node.id)?)?;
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
                    moved.saved_work =
                        tokio::task::spawn_blocking(move || git.save_work(&project, &worktree))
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
        {
            let mut rail = self.shared.rail();
            for item in &moved.nodes {
                let node = &item.node;
                let parent = node.parent.as_ref().and_then(|old| {
                    made.ids
                        .iter()
                        .find(|id| &id.from == old)
                        .map(|id| id.to.clone())
                });
                let attribution = node.door().and_then(|door| door.start_attribution.clone());
                let spawner = item.spawner.as_ref().map(|old| {
                    made.ids
                        .iter()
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
                made.ids.push(MovedId {
                    from: node.id.clone(),
                    to: inserted.id.clone(),
                });
                if let Some(status) = node.status() {
                    self.shared
                        .rail_view
                        .keep_status(&inserted.id, Some(status.clone()));
                }
            }
        }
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
                    self.shared.rail().set_worktree(
                        rail::agent_id(to)?,
                        &contracts::agent::Worktree {
                            path: worktree.path.to_string_lossy().into_owned(),
                            branch: worktree.branch.clone(),
                            base: worktree.base.clone(),
                            adopted: false,
                        },
                        worktree.location.as_ref(),
                    )?;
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
            let mut rail = self.shared.rail();
            let id = rail::agent_id(to)?;
            rail.save_conversation(id, &conversation.session, &folder.to_string_lossy())?;
            rail.save_conversation_yolo(id, conversation.yolo)?;
        }
        Ok(())
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    async fn make_folder(
        &self,
        moved: &RailMove,
        item: &MovedNode,
        to: &str,
        made: &mut Made,
    ) -> Result<(worktree::Worktree, bool), RpcError> {
        if !self.shared.rail().get_worktrees()?.on {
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
        let made_one = tokio::task::spawn_blocking(move || {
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

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
    async fn undo_moved_in(&self, made: Made) {
        let (git, project) = (self.shared.git.bounded(), self.project_dir().to_owned());
        let worktrees = made.worktrees;
        for transcript in &made.transcripts {
            if let Err(error) = std::fs::remove_file(transcript) {
                log::warn!("agents: could not undo a moved conversation: {error}");
            }
        }
        let _ = tokio::task::spawn_blocking(move || {
            for worktree in worktrees {
                let (git, project) = git.at(worktree.location.as_ref(), &project);
                let _ = git.drop_saved(&project, &worktree.agent_key());
                if let Err(error) = git.discard(&project, &worktree) {
                    log::warn!("agents: could not undo a moved Worktree: {error}");
                }
            }
        })
        .await;
        let mut rail = self.shared.rail();
        for id in made.ids.iter().rev() {
            self.shared.rail_view.keep_status(&id.to, None);
            if let Ok(id) = rail::agent_id(&id.to)
                && let Err(error) = rail.remove(id)
            {
                log::warn!("agents: could not undo a moved Rail row: {error}");
            }
        }
    }
}

impl Agents {
    pub fn claude_sessions_below(
        &self,
        ids: &[String],
    ) -> Result<Vec<(String, String, std::path::PathBuf)>, RpcError> {
        let tree = self.shared.tree()?;
        let mut nodes = Vec::new();
        for id in ids {
            nodes.extend(tree.iter().filter(|node| &node.id == id).cloned());
            collect_below(&tree, id, &mut nodes);
        }
        let rail = self.shared.rail();
        let mut sessions = Vec::new();
        for node in nodes {
            let claude =
                models::adapter(node.engine().as_deref()).ok() == Some(models::Adapter::ClaudeCode);
            if node.kind() == NodeKind::Agent
                && claude
                && let Some((session, cwd)) = rail.conversation(rail::agent_id(&node.id)?)?
            {
                sessions.push((node.id.clone(), session, std::path::PathBuf::from(cwd)));
            }
        }
        Ok(sessions)
    }

    pub async fn release_shared_copies(&self, sessions: Vec<(String, String, std::path::PathBuf)>) {
        let on_rail: Vec<String> = match self.shared.tree() {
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
