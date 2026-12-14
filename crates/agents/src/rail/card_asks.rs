//! A8666a: the Card asks a row keeps.

use super::*;

impl Rail {
    /// A8666a: replace `id`'s Card asks; a no-op write is skipped so `agents.db` keeps its revision.
    pub fn record_card_asks(
        &mut self,
        id: AgentId,
        asks: &[contracts::agent::CardAsk],
    ) -> Result<bool, StoreError> {
        let json = serde_json::to_string(asks)?;
        let kept: Option<Option<String>> = self
            .db
            .query_row(
                "SELECT card_asks FROM nodes WHERE id = ?",
                params![id.get()],
                |row| row.get(0),
            )
            .optional()?;
        match kept {
            None => Err(StoreError::not_found(GONE_AGENT)),
            Some(Some(kept)) if kept == json => Ok(false),
            Some(_) => {
                self.db.execute(
                    "UPDATE nodes SET card_asks = ? WHERE id = ?",
                    params![json, id.get()],
                )?;
                self.card_changed.notify_one();
                Ok(true)
            }
        }
    }

    pub(crate) fn card_changed(&self) -> std::sync::Arc<tokio::sync::Notify> {
        std::sync::Arc::clone(&self.card_changed)
    }

    /// A8666b: the numbers that keep a Card ask open: named by an ask with no proof whose last
    /// read did not finish them all.
    pub(crate) fn open_card_numbers(&self) -> Result<std::collections::BTreeSet<u32>, StoreError> {
        let mut stmt = self
            .db
            .prepare("SELECT card_asks FROM nodes WHERE card_asks IS NOT NULL")?;
        let lists = stmt.query_map([], |row| row.get::<_, String>(0))?;
        let mut numbers = std::collections::BTreeSet::new();
        for json in lists {
            let asks: Vec<contracts::agent::CardAsk> =
                serde_json::from_str(&json?).unwrap_or_default();
            for ask in asks.iter().filter(|ask| {
                crate::card_asks::state(ask, &self.reads) == contracts::agent::CardAskState::Open
            }) {
                numbers.extend(crate::card_asks::named(ask));
            }
        }
        Ok(numbers)
    }

    /// A8666b: keep what a round read; whether any number's answer changed.
    pub(crate) fn keep_reads(&mut self, reads: std::collections::BTreeMap<u32, bool>) -> bool {
        let changed = reads != self.reads;
        self.reads = reads;
        changed
    }
}

impl Rail {
    pub(crate) fn keep_pr_needs(
        &mut self,
        needs: std::collections::BTreeMap<String, (contracts::agent::PrNeed, u32)>,
    ) -> bool {
        let changed = needs != self.pr_needs;
        self.pr_needs = needs;
        changed
    }
}
