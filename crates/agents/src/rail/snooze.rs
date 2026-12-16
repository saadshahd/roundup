use super::*;

impl Rail {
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
