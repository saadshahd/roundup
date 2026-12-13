//! MC20, SP8684l: an Agent's Mark is read from the Project database once, held here, and written
//! through when a report moves it, on a connection the Agent keeps.

use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

/// One Agent's Mark and the connection that writes it. A report of the Agent holds it from its
/// check to its write, so a repeat never races its twin; another Agent's report never waits for it.
#[derive(Default)]
pub(crate) struct Held {
    /// `None` until it is read from the database.
    pub(crate) seq: Option<u64>,
    /// Opened by the first read or write; dropped when a statement on it fails, and opened again by
    /// the next, so a report pays no connection's schema parse.
    db: Option<rusqlite::Connection>,
}

impl Held {
    /// Run `work` on the Agent's connection to `path`, on the blocking pool.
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
    Ok(db)
}

/// MC20: each Agent's `Held`, by Agent id.
#[derive(Default)]
pub(crate) struct Marks(parking_lot::Mutex<HashMap<String, Arc<tokio::sync::Mutex<Held>>>>);

impl Marks {
    pub(crate) fn of(&self, agent: &str) -> Arc<tokio::sync::Mutex<Held>> {
        Arc::clone(self.0.lock().entry(agent.to_owned()).or_default())
    }
}
