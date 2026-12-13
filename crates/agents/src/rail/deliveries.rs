use super::*;

impl Rail {
    /// U7946b: Rail id to the cause of its first prompt's delivery, for each one that did not land.
    pub(crate) fn undelivered_prompts(&self) -> Result<Vec<(String, String)>, StoreError> {
        let rev = self.undelivered_rev.load(Ordering::Acquire);
        if let Some((at, rows)) = &*self.undelivered_cache.borrow()
            && *at == rev
        {
            return Ok(rows.clone());
        }
        #[cfg(test)]
        self.undelivered_queries
            .set(self.undelivered_queries.get() + 1);
        let mut query = self.db.prepare(
            "SELECT r.agent,d.cause FROM instruction_deliveries d JOIN instruction_revisions r ON r.revision=d.revision
             WHERE d.state IN ('refused','uncertain') AND d.cause IS NOT NULL
             AND d.id=(SELECT MAX(l.id) FROM instruction_deliveries l JOIN instruction_revisions q ON q.revision=l.revision WHERE q.agent=r.agent)
             ORDER BY d.id",
        )?;
        let rows = query
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        *self.undelivered_cache.borrow_mut() = Some((rev, rows.clone()));
        Ok(rows)
    }

    /// R8883a: count one more write try of `delivery` and return how many it has had.
    pub(crate) fn note_instruction_try(&mut self, delivery: &str) -> Result<u32, StoreError> {
        self.db.execute(
            "UPDATE instruction_deliveries SET tries=tries+1 WHERE id=?",
            [delivery],
        )?;
        Ok(self.db.query_row(
            "SELECT tries FROM instruction_deliveries WHERE id=?",
            [delivery],
            |row| row.get(0),
        )?)
    }

    /// R8883a: every first delivery still `prepared` after a refused write, as Rail id, Attempt and
    /// text, for a reopen to write again.
    pub(crate) fn retrying_first_instructions(
        &self,
    ) -> Result<Vec<(String, String, String)>, StoreError> {
        let mut query = self.db.prepare(
            "SELECT r.agent,d.attempt,d.text FROM instruction_deliveries d JOIN instruction_revisions r ON r.revision=d.revision
             WHERE d.first=1 AND d.state='prepared' AND d.tries>0 ORDER BY d.id",
        )?;
        let rows = query
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows)
    }

    /// R8883b: the delivery is `refused` with `cause`, which `undelivered_prompts` reads.
    pub(crate) fn refuse_instruction(
        &mut self,
        delivery: &str,
        cause: &str,
    ) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE instruction_deliveries SET state='refused', cause=COALESCE(cause,?) WHERE id=? AND state IN ('prepared','refused')",
            params![cause, delivery],
        )?;
        self.undelivered_rev.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub(crate) fn instruction_state(
        &mut self,
        delivery: &str,
        state: contracts::agent::InstructionState,
    ) -> Result<(), StoreError> {
        let state = serde_json::to_value(state)?;
        self.db.execute(
            "UPDATE instruction_deliveries SET state=?, cause=NULL WHERE id=?",
            params![state.as_str(), delivery],
        )?;
        self.undelivered_rev.fetch_add(1, Ordering::Release);
        Ok(())
    }
}
