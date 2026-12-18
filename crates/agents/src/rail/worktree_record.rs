//! A node's Worktree record, and the ownership proof provisioning keeps until it is ready (G6).
use super::*;

impl Rail {
    pub fn mark_worktree_provisioning(
        &mut self,
        id: AgentId,
        plan: &crate::worktree::Provision,
    ) -> Result<(), StoreError> {
        self.db.execute("UPDATE nodes SET worktree_state='provisioning', worktree_path=?, worktree_branch=?, worktree_base=?, worktree_owner=?, worktree_commit=? WHERE id=?", params![plan.worktree.path.to_string_lossy(), plan.worktree.branch, plan.worktree.base, plan.owner, plan.commit, id.get()])?;
        Ok(())
    }

    /// Each node with a Worktree record still owned by provisioning, with its plan and whether
    /// it reached `ready`; the plan is `None` for a legacy record with no ownership proof (G6),
    /// which no caller may clean up.
    pub fn provisioning(
        &self,
    ) -> Result<Vec<(RailNode, Option<crate::worktree::Provision>, bool)>, StoreError> {
        let mut records = Vec::new();
        for node in load_nodes(&self.db, true)? {
            let (state, owner, commit): (Option<String>, Option<String>, Option<String>) =
                self.db.query_row(
                    "SELECT worktree_state, worktree_owner, worktree_commit FROM nodes WHERE id=?",
                    [&node.id],
                    |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
                )?;
            if state.as_deref() == Some("provisioning") && owner.is_none() {
                records.push((node.clone(), None, false));
                continue;
            }
            if let (Some(owner), Some(commit), Some(worktree)) = (owner, commit, &node.worktree()) {
                records.push((
                    node.clone(),
                    Some(crate::worktree::Provision {
                        worktree: crate::worktree::Worktree::from(worktree),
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

    /// Record a Worktree Provisioning made for `id`, just before its Terminal starts.
    pub fn set_worktree(&mut self, id: AgentId, worktree: &Worktree) -> Result<(), StoreError> {
        let path = worktree.path.as_str();
        self.db.execute(
            "UPDATE nodes SET worktree_path = ?, worktree_branch = ?, worktree_base = ?,
                    worktree_adopted = ?, worktree_state = 'ready' WHERE id = ?",
            params![
                path,
                worktree.branch,
                worktree.base,
                worktree.adopted,
                id.get()
            ],
        )?;
        Ok(())
    }

    /// RB8811: the Agent's own folder is on `branch` now; the record follows it.
    pub fn follow_worktree_branch(&mut self, id: AgentId, branch: &str) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE nodes SET worktree_branch = ? WHERE id = ?",
            params![branch, id.get()],
        )?;
        Ok(())
    }

    /// Undo `mark_worktree_provisioning`/`set_worktree` for a node that keeps its place on the
    /// Rail (`rail.startDoor`'s own failure path; a failed `agent.spawn` deletes the node outright).
    pub fn clear_worktree(&mut self, id: AgentId) -> Result<(), StoreError> {
        self.db
            .execute(
                "UPDATE nodes SET worktree_path = NULL, worktree_branch = NULL,
                    worktree_base = NULL, worktree_adopted = 0, worktree_state = NULL, worktree_owner=NULL, worktree_commit=NULL WHERE id = ?",
                params![id.get()],
            )
            ?;
        Ok(())
    }
}
