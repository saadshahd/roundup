use super::*;

impl Agents {
    /// SCL8673a: why a Door may not clear Agent `node` as finished work; `None` when it may. Stored
    /// records and the Worktree's git state only: it starts and stops nothing.
    pub async fn clear_refusal(
        &self,
        node: &RailNode,
        adopted: bool,
    ) -> Result<Option<contracts::workstream::ClearRefusal>, RpcError> {
        use contracts::workstream::ClearRefusal;
        let stopped =
            node.door().and_then(|door| door.ended_by) == Some(contracts::agent::EndedBy::UserStop);
        if stopped && adopted {
            return Ok(None);
        }
        let Some(status) = node.status().filter(|_| !stopped) else {
            if stopped {
                return self.stopped_refusal(node).await;
            }
            return Ok(Some(ClearRefusal::NotFinished));
        };
        match status.kind {
            Kind::Idle | Kind::Done => {}
            Kind::NeedsYou | Kind::Blocked => return Ok(Some(ClearRefusal::Asking)),
            Kind::Working | Kind::Error => return Ok(Some(ClearRefusal::NotFinished)),
        }
        self.stopped_refusal(node).await
    }

    async fn stopped_refusal(
        &self,
        node: &RailNode,
    ) -> Result<Option<contracts::workstream::ClearRefusal>, RpcError> {
        use contracts::workstream::ClearRefusal;
        let Some(worktree) = node.worktree() else {
            return Ok(None);
        };
        let git = self.shared.git.bounded();
        let project = self.shared.project_dir.clone();
        let worktree = worktree::Worktree::from(&worktree);
        let (dirty, ahead) = tokio::task::spawn_blocking(move || git.unlanded(&project, &worktree))
            .await
            .map_err(RpcError::internal)??;
        let stopped =
            node.door().and_then(|door| door.ended_by) == Some(contracts::agent::EndedBy::UserStop);
        Ok(if stopped && dirty != 0 {
            Some(ClearRefusal::DirtyWorktree)
        } else if dirty != 0 || ahead != 0 {
            Some(ClearRefusal::Unlanded)
        } else {
            None
        })
    }

    /// SCL8673b: stop each of `ids` (finished, so nothing is lost) and retain their removal under
    /// `operation` for `rail.restore`. A landed Worktree stays on disk with its record.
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
