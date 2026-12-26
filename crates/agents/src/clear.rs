use super::*;
use contracts::workstream::ClearRefusal;

fn stopped_by_user(node: &RailNode) -> bool {
    node.door().and_then(|door| door.ended_by) == Some(contracts::agent::EndedBy::UserStop)
}

fn unmerged_reason(stopped: bool, dirty: bool, ahead: bool) -> Option<ClearRefusal> {
    if stopped && dirty {
        Some(ClearRefusal::DirtyWorktree)
    } else {
        (dirty || ahead).then_some(ClearRefusal::Unlanded)
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct ClearFacts {
    pub adopted: bool,
    pub waiting: bool,
    pub owns_open_todo: bool,
}

impl Agents {
    pub fn clear_hold(node: &RailNode, facts: ClearFacts) -> Option<ClearRefusal> {
        if !stopped_by_user(node) {
            let Some(status) = node.status() else {
                return Some(ClearRefusal::NotFinished);
            };
            match crate::waits::kind_apart_from_wakes(node).unwrap_or(status.kind) {
                Kind::Idle | Kind::Done => {}
                Kind::Blocked if facts.waiting => {}
                Kind::NeedsYou | Kind::Blocked => return Some(ClearRefusal::Asking),
                Kind::Working | Kind::Error => return Some(ClearRefusal::NotFinished),
            }
        }
        if facts.waiting {
            return Some(ClearRefusal::Waiting);
        }
        facts.owns_open_todo.then_some(ClearRefusal::OpenTodo)
    }

    pub async fn unmerged(
        &self,
        node: &RailNode,
        facts: ClearFacts,
    ) -> Result<Option<ClearRefusal>, RpcError> {
        let stopped = stopped_by_user(node);
        if stopped && facts.adopted {
            return Ok(None);
        }
        let Some(worktree) = self.shared.worktree_on_core(&node.id).await? else {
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
        Ok(unmerged_reason(stopped, dirty != 0, ahead != 0))
    }

    pub async fn kept_unmerged(
        &self,
        node: &RailNode,
        facts: ClearFacts,
    ) -> Result<Option<ClearRefusal>, RpcError> {
        let stopped = stopped_by_user(node);
        if stopped && facts.adopted {
            return Ok(None);
        }
        let Some(worktree) = self.shared.worktree_on_core(&node.id).await? else {
            return Ok(None);
        };
        if worktree.location.is_none() && !worktree.path.exists() {
            return self.unmerged(node, facts).await;
        }
        Ok(match self.worktree_state(&node.id, false).await {
            Ok(state) => unmerged_reason(stopped, state.dirty, state.ahead != 0),
            Err(_) => Some(ClearRefusal::WorktreeUnchecked),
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
