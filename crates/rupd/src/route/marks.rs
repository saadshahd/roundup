use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

#[derive(Default)]
pub(crate) struct LiveMark {
    pub(crate) seq: Option<u64>,
    pub(crate) unsaved: bool,
    db: Option<rusqlite::Connection>,
}

impl LiveMark {
    #[expect(
        clippy::disallowed_methods,
        reason = "each mark has one call at a time through &mut self; no lane fits it"
    )]
    pub(crate) async fn with_db<T: Send + 'static>(
        &mut self,
        path: PathBuf,
        work: impl FnOnce(&rusqlite::Connection) -> rusqlite::Result<T> + Send + 'static,
    ) -> rusqlite::Result<T> {
        let kept = self.db.take();
        let (db, result) = tokio::task::spawn_blocking(move || {
            let db = match kept {
                Some(db) => db,
                None => match open(&path) {
                    Ok(db) => db,
                    Err(err) => return (None, Err(err)),
                },
            };
            let result = work(&db);
            (result.is_ok().then_some(db), result)
        })
        .await
        .unwrap_or_else(|err| {
            (
                None,
                Err(rusqlite::Error::ToSqlConversionFailure(Box::new(err))),
            )
        });
        self.db = db;
        result
    }
}

fn open(path: &PathBuf) -> rusqlite::Result<rusqlite::Connection> {
    let db = rusqlite::Connection::open(path)?;
    db.busy_timeout(std::time::Duration::from_secs(5))?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    Ok(db)
}

#[derive(Default)]
pub(crate) struct Marks(parking_lot::Mutex<HashMap<String, Arc<tokio::sync::Mutex<LiveMark>>>>);

impl Marks {
    pub(crate) fn of(&self, agent: &str) -> Arc<tokio::sync::Mutex<LiveMark>> {
        Arc::clone(self.0.lock().entry(agent.to_owned()).or_default())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn a8473r_a_mark_commit_holds_no_write_lock_over_an_fsync() {
        let dir = tempfile::tempdir().unwrap();
        let _project = storage::connect(dir.path()).unwrap();
        let db = super::open(&dir.path().join("project.db")).unwrap();
        let read = |pragma| {
            db.pragma_query_value(None, pragma, |row| row.get::<_, rusqlite::types::Value>(0))
                .unwrap()
        };
        assert_eq!(read("journal_mode"), "wal".to_owned().into());
        assert_eq!(read("synchronous"), 1.into());
    }
}
