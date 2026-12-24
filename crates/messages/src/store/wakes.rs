use rusqlite::{OptionalExtension, params};

use crate::Error;
use crate::wake::Wake;

use super::Store;

impl Store {
    pub(crate) fn count_wakes(&self, waiter: &str) -> Result<u32, Error> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM wakes WHERE waiter = ?1",
                params![waiter],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn open_wake_on(&self, waiter: &str, ids: &[String]) -> Result<Option<u32>, Error> {
        let mut wanted = ids.to_vec();
        wanted.sort();
        Ok(self
            .wakes()?
            .into_iter()
            .find(|wake| {
                let mut named = wake.ids.clone();
                named.sort();
                wake.waiter == waiter && named == wanted
            })
            .map(|wake| wake.id))
    }

    pub(crate) fn renew_wake(&self, id: u32, wake: &Wake) -> Result<Wake, Error> {
        self.db
            .execute(
                "UPDATE wakes SET any_of = ?2, ids = ?3, finished = ?4, seen = ?5, due_at = ?6, created_at = ?7 WHERE id = ?1",
                params![
                    id,
                    wake.any_of,
                    list_text(&wake.ids),
                    list_text(&wake.finished),
                    wake.seen as i64,
                    wake.due_at,
                    wake.created_at
                ],
            )
            .map_err(Error::internal)?;
        self.wake(id)?
            .ok_or_else(|| Error::internal("wake request vanished while it was renewed"))
    }

    pub(crate) fn insert_wake(&self, wake: &Wake) -> Result<Wake, Error> {
        self.db
            .execute(
                "INSERT INTO wakes (waiter, any_of, ids, finished, seen, due_at, created_at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
                params![
                    wake.waiter,
                    wake.any_of,
                    list_text(&wake.ids),
                    list_text(&wake.finished),
                    wake.seen as i64,
                    wake.due_at,
                    wake.created_at
                ],
            )
            .map_err(Error::internal)?;
        let id = u32::try_from(self.db.last_insert_rowid()).map_err(Error::internal)?;
        self.wake(id)?
            .ok_or_else(|| Error::internal("wake request vanished right after it was saved"))
    }

    pub(crate) fn wakes(&self) -> Result<Vec<Wake>, Error> {
        self.db
            .prepare(
                "SELECT id, waiter, any_of, ids, finished, seen, due_at, created_at FROM wakes ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map([], row_to_wake)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn wake(&self, id: u32) -> Result<Option<Wake>, Error> {
        self.db
            .query_row(
                "SELECT id, waiter, any_of, ids, finished, seen, due_at, created_at FROM wakes WHERE id = ?1",
                params![id],
                row_to_wake,
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn set_due_if_missing(&self, id: u32, due_at: i64) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE wakes SET due_at = ?2 WHERE id = ?1 AND due_at IS NULL",
                params![id, due_at],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn update_wake(&self, id: u32, finished: &[String], seen: u64) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE wakes SET finished = ?2, seen = ?3 WHERE id = ?1",
                params![id, list_text(finished), seen as i64],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn delete_wake(&self, id: u32) -> Result<bool, Error> {
        self.db
            .execute("DELETE FROM wakes WHERE id = ?1", params![id])
            .map(|changed| changed > 0)
            .map_err(Error::internal)
    }

    pub(crate) fn end_ask(&self, message: u32) -> Result<bool, Error> {
        self.db
            .execute(
                "INSERT OR IGNORE INTO ended_asks (message) VALUES (?1)",
                params![message],
            )
            .map(|changed| changed > 0)
            .map_err(Error::internal)
    }

    pub(crate) fn ended_asks(&self) -> Result<Vec<u32>, Error> {
        self.db
            .prepare("SELECT message FROM ended_asks ORDER BY message")
            .and_then(|mut stmt| stmt.query_map([], |row| row.get(0))?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn delete_wakes_of(&self, waiter: &str) -> Result<(), Error> {
        self.db
            .execute("DELETE FROM wakes WHERE waiter = ?1", params![waiter])
            .map(drop)
            .map_err(Error::internal)
    }
}

fn list_text(list: &[String]) -> String {
    serde_json::to_string(list).unwrap_or_else(|_| "[]".to_owned())
}

fn from_list(column: usize, text: &str) -> rusqlite::Result<Vec<String>> {
    serde_json::from_str(text).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}

fn row_to_wake(row: &rusqlite::Row<'_>) -> rusqlite::Result<Wake> {
    let ids: String = row.get(3)?;
    let finished: String = row.get(4)?;
    Ok(Wake {
        id: row.get(0)?,
        waiter: row.get(1)?,
        any_of: row.get(2)?,
        ids: from_list(3, &ids)?,
        finished: from_list(4, &finished)?,
        seen: u64::try_from(row.get::<_, i64>(5)?).unwrap_or(0),
        due_at: row.get(6)?,
        created_at: row.get::<_, Option<i64>>(7)?.unwrap_or(0),
    })
}
