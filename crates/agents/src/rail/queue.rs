//! A3195, A3197: the Project's Queue, stored in the Rail's database.
use super::*;
use contracts::workstream::{QueueEntry, QueueFailure, StartChoice};

impl Rail {
    /// The entries in Queue order. An entry whose Workstream left the Rail goes first.
    pub fn queue_entries(&mut self) -> Result<Vec<QueueEntry>, StoreError> {
        self.db.execute(
            "DELETE FROM workstream_queue
             WHERE after_todo IS NULL OR workstream NOT IN (SELECT id FROM nodes)",
            [],
        )?;
        Ok(self
            .db
            .prepare(
                "SELECT workstream, after_todo, failure_code, failure_message
                 FROM workstream_queue ORDER BY ord",
            )?
            .query_map([], |row| {
                let after: u32 = row.get(1)?;
                let code: Option<i64> = row.get(2)?;
                Ok(QueueEntry {
                    workstream: row.get::<_, i64>(0)?.to_string(),
                    start: StartChoice::AfterTodo { todo: after },
                    failure: code.map(|code| QueueFailure {
                        code,
                        message: row.get(3).unwrap_or_default(),
                    }),
                })
            })?
            .collect::<Result<_, _>>()?)
    }

    /// Append `workstream` (a Rail id) last; `after` is the Todo it waits for.
    pub fn queue_push(&mut self, workstream: &str, after: u32) -> Result<(), StoreError> {
        let id: i64 = workstream.parse()?;
        self.db.execute(
            "INSERT OR REPLACE INTO workstream_queue (workstream, ord, after_todo)
                 VALUES (?, (SELECT COALESCE(MAX(ord) + 1, 0) FROM workstream_queue), ?)",
            params![id, after],
        )?;
        Ok(())
    }

    /// Whether an entry was removed.
    pub fn queue_remove(&mut self, workstream: &str) -> Result<bool, StoreError> {
        let id: i64 = workstream.parse()?;
        let removed = self
            .db
            .execute("DELETE FROM workstream_queue WHERE workstream = ?", [id])?;
        Ok(removed > 0)
    }

    /// Record (`Some`) or clear (`None`) the failure of an entry's last start.
    pub fn queue_fail(
        &mut self,
        workstream: &str,
        failure: Option<(i64, &str)>,
    ) -> Result<(), StoreError> {
        let id: i64 = workstream.parse()?;
        self.db
            .execute(
                "UPDATE workstream_queue SET failure_code = ?, failure_message = ? WHERE workstream = ?",
                params![failure.map(|f| f.0), failure.map(|f| f.1), id],
            )
            ?;
        Ok(())
    }
}
