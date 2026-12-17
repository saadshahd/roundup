use super::*;

impl Rail {
    pub(crate) fn set_later(&mut self, ids: &[String], later: bool) -> Result<bool, StoreError> {
        let tx = self.db.transaction()?;
        let nodes = load(&tx)?;
        let mut targets = Vec::with_capacity(ids.len());
        for wire in ids {
            let refuse =
                |why: &str| StoreError::invalid(format!("cannot move {wire} to Later: {why}"));
            let id = AgentId::parse(wire).ok_or_else(|| refuse("it is not a root item"))?;
            let node = find(&nodes, id).map_err(|_| refuse("it is not a root item"))?;
            if node.parent.is_some() {
                return Err(refuse("it is not a root item"));
            }
            targets.push(id);
        }
        let mut changed = false;
        for id in targets {
            changed |= tx.execute(
                "UPDATE nodes SET later = ?1 WHERE id = ?2 AND later <> ?1",
                params![later, id.get()],
            )? != 0;
        }
        tx.commit()?;
        Ok(changed)
    }

    pub(crate) fn set_snoozed_until(
        &mut self,
        id: AgentId,
        until: Option<i64>,
    ) -> Result<bool, StoreError> {
        let changed = self.db.execute(
            "UPDATE nodes SET snoozed_until = ?1 WHERE id = ?2 AND snoozed_until IS NOT ?1",
            params![until, id.get()],
        )? != 0;
        if changed {
            self.snooze_changed.notify_one();
        }
        Ok(changed)
    }

    pub(crate) fn expire_snoozes(&mut self, now: i64) -> Result<bool, StoreError> {
        Ok(self.db.execute(
            "UPDATE nodes SET snoozed_until = NULL WHERE snoozed_until <= ?",
            params![now],
        )? != 0)
    }

    pub(crate) fn next_snooze(&self) -> Result<Option<i64>, StoreError> {
        Ok(self
            .db
            .query_row("SELECT MIN(snoozed_until) FROM nodes", [], |row| row.get(0))?)
    }

    pub(crate) fn begin_scan(&mut self) -> bool {
        !std::mem::replace(&mut self.snooze_scanned, true)
    }

    pub(crate) fn snooze_changed(&self) -> Arc<tokio::sync::Notify> {
        Arc::clone(&self.snooze_changed)
    }
}
