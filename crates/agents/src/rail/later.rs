use super::*;

impl Rail {
    pub(crate) fn set_later(
        &mut self,
        ids: &[String],
        later: bool,
        until: Option<i64>,
    ) -> Result<bool, StoreError> {
        let tx = self.db.transaction()?;
        let nodes = load(&tx)?;
        let mut targets = Vec::with_capacity(ids.len());
        for wire in ids {
            let refuse =
                |why: &str| StoreError::invalid(format!("cannot move {wire} to Later: {why}"));
            let id = AgentId::parse(wire)
                .ok_or_else(|| refuse("it is neither an Agent nor a root item"))?;
            let node =
                find(&nodes, id).map_err(|_| refuse("it is neither an Agent nor a root item"))?;
            if node.parent.is_some() && node.kind() != NodeKind::Agent {
                return Err(refuse("it is neither an Agent nor a root item"));
            }
            targets.push(id);
        }
        let mut changed = false;
        for id in targets {
            changed |= tx.execute(
                "UPDATE nodes SET later = ?1, later_until = ?2, settled = 0, returned_at = NULL
                 WHERE id = ?3 AND (later <> ?1 OR later_until IS NOT ?2 OR settled <> 0
                     OR returned_at IS NOT NULL)",
                params![later, until.filter(|_| later), id.get()],
            )? != 0;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub(crate) fn set_settled(
        &mut self,
        ids: &[AgentId],
        settled: bool,
    ) -> Result<bool, StoreError> {
        let tx = self.db.transaction()?;
        let mut changed = false;
        for id in ids {
            changed |= tx.execute(
                "UPDATE nodes SET settled = ?1 WHERE id = ?2 AND settled <> ?1",
                params![settled, id.get()],
            )? != 0;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub(crate) fn unsettle_with_ancestors(&self, id: AgentId) -> Result<bool, StoreError> {
        Ok(self.db.execute(
            "WITH RECURSIVE up(id) AS (
                 SELECT ?1
                 UNION SELECT nodes.parent FROM nodes JOIN up ON nodes.id = up.id
                 WHERE nodes.parent IS NOT NULL
             )
             UPDATE nodes SET settled = 0 WHERE settled <> 0 AND id IN (SELECT id FROM up)",
            params![id.get()],
        )? != 0)
    }

    pub(crate) fn end_snoozes(&self, now: i64) -> Result<bool, StoreError> {
        Ok(self.db.execute(
            "UPDATE nodes SET later = 0, later_until = NULL, returned_at = ?1
             WHERE later_until <= ?1",
            params![now],
        )? != 0)
    }

    pub(crate) fn next_snooze_end(&self) -> Result<Option<i64>, StoreError> {
        Ok(self
            .db
            .query_row("SELECT MIN(later_until) FROM nodes", [], |row| row.get(0))?)
    }
}
