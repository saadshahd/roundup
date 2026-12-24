use super::*;

#[derive(Clone, Copy, Debug, Default)]
pub struct ClearFacts {
    pub adopted: bool,
    pub waiting: bool,
    pub owns_open_todo: bool,
}

impl Agents {
    pub async fn clear_refusal(
        &self,
        node: &RailNode,
        facts: ClearFacts,
    ) -> Result<Option<contracts::workstream::ClearRefusal>, RpcError> {
        use contracts::workstream::ClearRefusal;
        let stopped =
            node.door().and_then(|door| door.ended_by) == Some(contracts::agent::EndedBy::UserStop);
        if !(stopped && facts.adopted) {
            let Some(status) = node.status().filter(|_| !stopped) else {
                if !stopped {
                    return Ok(Some(ClearRefusal::NotFinished));
                }
                return self.stay_refusal(node, stopped, facts).await;
            };
            match crate::waits::kind_apart_from_wakes(node).unwrap_or(status.kind) {
                Kind::Idle | Kind::Done => {}
                Kind::Blocked if facts.waiting => {}
                Kind::NeedsYou | Kind::Blocked => return Ok(Some(ClearRefusal::Asking)),
                Kind::Working | Kind::Error => return Ok(Some(ClearRefusal::NotFinished)),
            }
        }
        self.stay_refusal(node, stopped, facts).await
    }

    async fn stay_refusal(
        &self,
        node: &RailNode,
        stopped: bool,
        facts: ClearFacts,
    ) -> Result<Option<contracts::workstream::ClearRefusal>, RpcError> {
        use contracts::workstream::ClearRefusal;
        if facts.waiting {
            return Ok(Some(ClearRefusal::Waiting));
        }
        if facts.owns_open_todo {
            return Ok(Some(ClearRefusal::OpenTodo));
        }
        if stopped && facts.adopted {
            return Ok(None);
        }
        self.stopped_refusal(node, stopped).await
    }

    async fn stopped_refusal(
        &self,
        node: &RailNode,
        stopped: bool,
    ) -> Result<Option<contracts::workstream::ClearRefusal>, RpcError> {
        use contracts::workstream::ClearRefusal;
        let Some(worktree) = self.shared.worktree_of(&node.id)? else {
            return Ok(None);
        };
        let (git, project) = self
            .shared
            .git
            .bounded()
            .at(worktree.location.as_ref(), &self.shared.project_dir);
        let Ok((dirty, ahead)) = crate::lane::unlaned()
            .joined(move || git.unlanded(&project, &worktree))
            .await
            .map_err(RpcError::internal)?
        else {
            return Ok(Some(ClearRefusal::WorktreeUnchecked));
        };
        Ok(if stopped && dirty != 0 {
            Some(ClearRefusal::DirtyWorktree)
        } else if dirty != 0 || ahead != 0 {
            Some(ClearRefusal::Unlanded)
        } else {
            None
        })
    }

    pub async fn clear_reversible<T: Send + 'static>(
        &self,
        actor: Actor,
        ids: Vec<String>,
        operation: &str,
        apply: impl FnOnce(&rusqlite::Transaction, &mut Removal) -> Result<T, RpcError> + Send + 'static,
    ) -> Result<(Removal, T), RpcError> {
        for id in &ids {
            self.shared
                .end_with(
                    actor.clone(),
                    id,
                    Ending::StopForRemoval,
                    RailPublication::Coordinator,
                )
                .await?;
        }
        self.retain_with(actor, ids, operation, true, false, apply)
            .await
            .map(|(removal, out, _)| (removal, out))
    }
}
