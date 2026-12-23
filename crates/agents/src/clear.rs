use super::*;

impl Agents {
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
                return self.stopped_refusal(node, stopped).await;
            }
            return Ok(Some(ClearRefusal::NotFinished));
        };
        match status.kind {
            Kind::Idle | Kind::Done => {}
            Kind::NeedsYou | Kind::Blocked => return Ok(Some(ClearRefusal::Asking)),
            Kind::Working | Kind::Error => return Ok(Some(ClearRefusal::NotFinished)),
        }
        self.stopped_refusal(node, stopped).await
    }

    #[expect(clippy::disallowed_methods, reason = "LN11662 exception")]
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
        let Ok((dirty, ahead)) =
            tokio::task::spawn_blocking(move || git.unlanded(&project, &worktree))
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
