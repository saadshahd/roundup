use super::*;

const TARGET: &str = r#"{"id":"<what you changed>","revision":"<its revision>"}"#;
const STATE: &str = r#""reported""#;
const CHECK: &str = r#"{"kind":"unsupported","source":"<what you checked>"}"#;

fn hint_text(delivery: &str) -> String {
    format!(
        "When done, call `message_report` with `key`: \"report-{delivery}\" and `delivery`: \"{delivery}\"; leave `output` out unless you published a Deliverable. Pass `target`: {TARGET}, `state`: {STATE} and `check`: {CHECK}. Then end."
    )
}

impl Rail {
    pub(crate) fn carry_instructions(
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
        let hint = hint_text(delivery);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn i10569b_the_report_hint_examples_pass_the_schema() {
        let hint = hint_text("7");
        for example in [TARGET, STATE, CHECK] {
            assert!(hint.contains(example), "{hint}");
        }
        let params = serde_json::json!({
            "project": "p", "id": "me", "key": "report-7", "delivery": "7",
            "result": "r", "next": "n",
            "target": serde_json::from_str::<serde_json::Value>(TARGET).unwrap(),
            "state": serde_json::from_str::<serde_json::Value>(STATE).unwrap(),
            "check": serde_json::from_str::<serde_json::Value>(CHECK).unwrap(),
        });
        serde_json::from_value::<contracts::message::ReportParams>(params).unwrap();
    }
}
