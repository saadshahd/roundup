use super::*;
use contracts::workstream::{QueueEntry, QueueFailure, StartChoice};

impl Rail {
    pub fn queue_entries(&mut self) -> Result<Vec<QueueEntry>, StoreError> {
        let stale: bool = self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM workstream_queue
             WHERE after_todo IS NULL OR workstream NOT IN (SELECT id FROM nodes))",
            [],
            |row| row.get(0),
        )?;
        if stale {
            self.db.execute(
                "DELETE FROM workstream_queue
                 WHERE after_todo IS NULL OR workstream NOT IN (SELECT id FROM nodes)",
                [],
            )?;
        }
        Ok(self
            .db
            .prepare(
                "SELECT workstream, after_todo, failure_code, failure_message
                 FROM workstream_queue
                 WHERE workstream NOT IN (SELECT id FROM nodes WHERE terminal_id IS NOT NULL)
                 ORDER BY ord",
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

    pub fn queue_push(&mut self, workstream: &str, after: u32) -> Result<(), StoreError> {
        let id: i64 = workstream.parse()?;
        self.db.execute(
            "INSERT OR REPLACE INTO workstream_queue (workstream, ord, after_todo)
                 VALUES (?, (SELECT COALESCE(MAX(ord) + 1, 0) FROM workstream_queue), ?)",
            params![id, after],
        )?;
        Ok(())
    }

    pub fn queue_remove(&mut self, workstream: &str) -> Result<bool, StoreError> {
        let id: i64 = workstream.parse()?;
        let removed = self
            .db
            .execute("DELETE FROM workstream_queue WHERE workstream = ?", [id])?;
        Ok(removed > 0)
    }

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
