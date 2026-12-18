use super::*;
use crate::worktree::WorktreeLocation;

impl Rail {
    pub fn mark_worktree_provisioning(
        &mut self,
        id: AgentId,
        plan: &crate::worktree::Provision,
    ) -> Result<(), StoreError> {
        let location = location_column(plan.worktree.location.as_ref())?;
        self.db.execute("UPDATE nodes SET worktree_state='provisioning', worktree_path=?, worktree_branch=?, worktree_base=?, worktree_owner=?, worktree_commit=?, worktree_location=? WHERE id=?", params![plan.worktree.path.to_string_lossy(), plan.worktree.branch, plan.worktree.base, plan.owner, plan.commit, location, id.get()])?;
        Ok(())
    }

    pub fn provisioning(
        &self,
    ) -> Result<Vec<(RailNode, Option<crate::worktree::Provision>, bool)>, StoreError> {
        let mut records = Vec::new();
        for node in load_nodes(&self.db, true)? {
            let (state, owner, commit, location): (
                Option<String>,
                Option<String>,
                Option<String>,
                Option<String>,
            ) = self.db.query_row(
                "SELECT worktree_state, worktree_owner, worktree_commit, worktree_location FROM nodes WHERE id=?",
                [&node.id],
                |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?)),
            )?;
            if state.as_deref() == Some("provisioning") && owner.is_none() {
                records.push((node.clone(), None, false));
                continue;
            }
            if let (Some(owner), Some(commit), Some(worktree)) = (owner, commit, &node.worktree()) {
                records.push((
                    node.clone(),
                    Some(crate::worktree::Provision {
                        worktree: crate::worktree::Worktree::of(
                            &node.id,
                            worktree,
                            location_of(location.as_deref())?,
                        ),
                        owner,
                        commit,
                    }),
                    state.as_deref() == Some("ready"),
                ));
            }
        }
        Ok(records)
    }

    pub fn clear_provisioning_owner(&mut self, id: AgentId) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE nodes SET worktree_owner=NULL, worktree_commit=NULL WHERE id=?",
            [id.get()],
        )?;
        Ok(())
    }

    pub fn set_worktree(
        &mut self,
        id: AgentId,
        worktree: &Worktree,
        location: Option<&WorktreeLocation>,
    ) -> Result<(), StoreError> {
        let path = worktree.path.as_str();
        let location = location_column(location)?;
        self.db.execute(
            "UPDATE nodes SET worktree_path = ?, worktree_branch = ?, worktree_base = ?,
                    worktree_adopted = ?, worktree_location = ?, worktree_state = 'ready'
                    WHERE id = ?",
            params![
                path,
                worktree.branch,
                worktree.base,
                worktree.adopted,
                location,
                id.get()
            ],
        )?;
        Ok(())
    }

    pub fn move_to(
        &mut self,
        id: AgentId,
        machine: Option<&str>,
        worktree: &crate::worktree::Worktree,
        conversation_cwd: &str,
    ) -> Result<(), StoreError> {
        let location = location_column(worktree.location.as_ref())?;
        let changed = self.db.execute(
            "UPDATE nodes SET machine = ?, worktree_path = ?, worktree_branch = ?, worktree_base = ?,
                    worktree_adopted = ?, worktree_location = ?, worktree_state = 'ready',
                    conversation_cwd = ? WHERE id = ?",
            params![
                machine,
                worktree.path.to_string_lossy(),
                worktree.branch,
                worktree.base,
                worktree.adopted,
                location,
                conversation_cwd,
                id.get()
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::not_found(GONE_AGENT));
        }
        Ok(())
    }

    pub fn worktree_location(&self, id: AgentId) -> Result<Option<WorktreeLocation>, StoreError> {
        let location: Option<String> = self
            .db
            .query_row(
                "SELECT worktree_location FROM nodes WHERE id = ?",
                [id.get()],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        location_of(location.as_deref())
    }

    pub fn worktree_of(
        &self,
        node: &RailNode,
    ) -> Result<Option<crate::worktree::Worktree>, StoreError> {
        let Some(record) = node.worktree() else {
            return Ok(None);
        };
        let location = self.worktree_location(agent_id(&node.id)?)?;
        Ok(Some(crate::worktree::Worktree::of(
            &node.id, &record, location,
        )))
    }

    pub fn follow_worktree_branch(&mut self, id: AgentId, branch: &str) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE nodes SET worktree_branch = ? WHERE id = ?",
            params![branch, id.get()],
        )?;
        Ok(())
    }

    pub fn clear_worktree(&mut self, id: AgentId) -> Result<(), StoreError> {
        self.db
            .execute(
                "UPDATE nodes SET worktree_path = NULL, worktree_branch = NULL,
                    worktree_base = NULL, worktree_adopted = 0, worktree_state = NULL, worktree_owner=NULL, worktree_commit=NULL,
                    worktree_location = NULL WHERE id = ?",
                params![id.get()],
            )
            ?;
        Ok(())
    }
}

fn location_column(location: Option<&WorktreeLocation>) -> Result<Option<String>, StoreError> {
    Ok(location.map(serde_json::to_string).transpose()?)
}

fn location_of(column: Option<&str>) -> Result<Option<WorktreeLocation>, StoreError> {
    Ok(column.map(serde_json::from_str).transpose()?)
}
