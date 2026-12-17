use super::*;

impl Rail {
    pub(super) fn carry_instructions(
        &mut self,
        agent: AgentId,
        from: &str,
        to: &str,
    ) -> Result<(), StoreError> {
        self.db.execute(
            "UPDATE instruction_deliveries SET attempt=?1 WHERE attempt=?2 AND state='submitted'
             AND revision IN (SELECT revision FROM instruction_revisions WHERE agent=?3)",
            params![to, from, agent.to_string()],
        )?;
        self.undelivered_rev.fetch_add(1, Ordering::Release);
        Ok(())
    }

    pub(crate) fn prepare_hinted(
        &mut self,
        agent: AgentId,
        revision: &str,
        attempt: &str,
        text: &str,
        first: bool,
    ) -> Result<(String, String), StoreError> {
        let delivery = self.prepare_instruction(revision, attempt, text, first)?;
        let kept = if self.role(agent)? == Some(contracts::agent::SpawnRole::Job) {
            self.add_report_hint(&delivery)?
        } else {
            text.to_owned()
        };
        Ok((delivery, kept))
    }

    /// SCL9784a: a Job's delivered text names the `key` and `delivery` its report passes, ahead of
    /// a closing pin line, which stays last (A8645f). Returns the text kept.
    fn add_report_hint(&mut self, delivery: &str) -> Result<String, StoreError> {
        let text: String = self.db.query_row(
            "SELECT text FROM instruction_deliveries WHERE id=?",
            [delivery],
            |row| row.get(0),
        )?;
        let hint = format!(
            "When done, call `message_report` with `key`: \"report-{delivery}\" and `delivery`: \"{delivery}\"; leave `output` out unless you published a Deliverable. Then end."
        );
        let text = match text.rfind("\n\nPinned: ") {
            Some(at) => format!("{}\n\n{hint}{}", &text[..at], &text[at..]),
            None => format!("{text}\n\n{hint}"),
        };
        self.db.execute(
            "UPDATE instruction_deliveries SET text=?1 WHERE id=?2",
            params![text, delivery],
        )?;
        Ok(text)
    }
}
