use std::collections::HashMap;
use std::path::Path;

use contracts::extension::LastAnswer;
use parking_lot::Mutex;
use rusqlite::{Connection, OptionalExtension};
use serde_json::Value;

pub(super) struct Store(Mutex<Connection>);

impl Store {
    pub(super) fn open(path: &Path) -> rusqlite::Result<Self> {
        let db = Connection::open(path)?;
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        Ok(Self(Mutex::new(db)))
    }

    pub(super) fn read(&self, dir: &str, key: &str) -> rusqlite::Result<Value> {
        let text: Option<String> = self
            .0
            .lock()
            .query_row(
                "SELECT value FROM extension_store WHERE dir = ?1 AND key = ?2",
                [dir, key],
                |row| row.get(0),
            )
            .optional()?;
        Ok(text
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or(Value::Null))
    }

    pub(super) fn write(&self, dir: &str, key: &str, value: &Value) -> rusqlite::Result<()> {
        self.0.lock().execute(
            "INSERT INTO extension_store(dir, key, value) VALUES (?1, ?2, ?3)
             ON CONFLICT(dir, key) DO UPDATE SET value = excluded.value",
            [dir, key, &value.to_string()],
        )?;
        Ok(())
    }

    pub(super) fn take(&self, dir: &str, key: &str) -> rusqlite::Result<Value> {
        let old = self.read(dir, key)?;
        self.0.lock().execute(
            "DELETE FROM extension_store WHERE dir = ?1 AND key = ?2",
            [dir, key],
        )?;
        Ok(old)
    }

    pub(super) fn answers(&self) -> rusqlite::Result<HashMap<String, LastAnswer>> {
        let db = self.0.lock();
        let mut all = db.prepare("SELECT dir, answer FROM extension_answers")?;
        let rows = all
            .query_map([], |row| {
                Ok((row.get::<_, String>(0)?, row.get::<_, String>(1)?))
            })?
            .collect::<Result<Vec<_>, _>>()?;
        Ok(rows
            .into_iter()
            .filter_map(|(dir, answer)| Some((dir, serde_json::from_str(&answer).ok()?)))
            .collect())
    }

    pub(super) fn keep_answer(&self, dir: &str, answer: &LastAnswer) -> rusqlite::Result<()> {
        let db = self.0.lock();
        match serde_json::to_string(answer) {
            Ok(text) if *answer != LastAnswer::Unasked => db.execute(
                "INSERT INTO extension_answers(dir, answer) VALUES (?1, ?2)
                 ON CONFLICT(dir) DO UPDATE SET answer = excluded.answer",
                [dir, &text],
            )?,
            _ => db.execute("DELETE FROM extension_answers WHERE dir = ?1", [dir])?,
        };
        Ok(())
    }

    pub(super) fn forget(&self, dir: &str) -> rusqlite::Result<()> {
        let db = self.0.lock();
        db.execute("DELETE FROM extension_store WHERE dir = ?1", [dir])?;
        db.execute("DELETE FROM extension_answers WHERE dir = ?1", [dir])?;
        Ok(())
    }
}
