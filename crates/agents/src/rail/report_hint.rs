use super::*;
use rusqlite::OptionalExtension;

fn hint_text(delivery: &str) -> String {
    let (result, caveat) = (
        contracts::message::REPORT_RESULT_MAX,
        contracts::message::REPORT_CAVEAT_MAX,
    );
    format!(
        r#"When done, call `message_report` with {{"key":"report-{delivery}","delivery":"{delivery}","target":{{"id":"<what you changed>","revision":"<its revision>"}},"result":"<what you did>","next":"<what comes next, or empty>","state":"reported","check":{{"kind":"unsupported","source":"<what you checked>"}}}}; add `output` only when you published a Deliverable. When your order has "Done when", set `check` to the proof that meets it: `pr-checks` with the repository, number and head for a PR's checks; `publication` with its digest, plus `output`, for a published file or Pad revision; `pad-pick` with the Pad and block for the user's pick in a Pad; else `unsupported`, naming what was checked. `result` and `next` take at most {result} bytes each, and each of `caveats` at most {caveat}; a longer one is refused. A key is spent once used: a changed report for the same delivery takes `report-{delivery}-2`, `-3` and so on. Then end."#
    )
}

pub(crate) fn hint_reserve() -> usize {
    hint_text(&"9".repeat(20)).len() + "\n\n".len()
}

impl Rail {
    pub(crate) fn first_order_message(&self, agent: AgentId) -> Result<Option<u32>, StoreError> {
        Ok(self.db.query_row(
            "SELECT d.stored FROM instruction_deliveries d JOIN instruction_revisions r ON r.revision=d.revision
             WHERE r.agent=?1 AND d.first=1 AND d.stored IS NOT NULL
               AND d.revision=(SELECT max(revision) FROM instruction_revisions WHERE agent=?1 AND message IS NULL)
             ORDER BY d.id DESC LIMIT 1",
            [agent.to_string()], |row| row.get(0),
        ).optional()?)
    }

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
    fn pd11239d_the_report_hint_passes_the_schema_as_written() {
        let hint = hint_text("7");
        let start = hint.find('{').unwrap();
        let end = hint.rfind('}').unwrap();
        let params: serde_json::Value = serde_json::from_str(&hint[start..=end]).unwrap();
        let report = serde_json::from_value::<contracts::message::ReportParams>(params).unwrap();
        assert_eq!(report.delivery, "7");
        assert!(report.output.is_none());
    }

    #[test]
    fn rkr2_the_report_hint_names_the_key_for_a_second_report() {
        let hint = hint_text("7");
        assert!(hint.contains(r#""key":"report-7""#));
        assert!(hint.contains("A key is spent once used"));
        assert!(hint.contains("`report-7-2`, `-3` and so on"));
    }

    #[test]
    fn ax11690b_the_report_hint_states_the_caps() {
        let schema = schemars::schema_for!(contracts::message::ReportParams);
        let props = &schema.as_value()["properties"];
        let hint = hint_text("7");
        assert!(hint.contains(&format!(
            "at most {} bytes each",
            props["result"]["maxLength"]
        )));
        assert!(hint.contains(&format!(
            "each of `caveats` at most {}",
            props["caveats"]["items"]["maxLength"]
        )));
    }

    #[test]
    fn rp5_the_report_hint_names_the_check_for_done_when() {
        let hint = hint_text("7");
        let at = hint.find("\"Done when\"").unwrap();
        for kind in ["pr-checks", "publication", "pad-pick"] {
            assert!(hint[at..].contains(&format!("`{kind}`")), "{kind}");
        }
    }
}
