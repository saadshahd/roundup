use std::path::Path;
use std::sync::{Mutex, MutexGuard};

use git2::{Oid, Repository};
use rusqlite::{Connection, OptionalExtension, params};

use super::{Reads, integrated, patch_id, shape};

const CAP: usize = 20_000;
const NONE: &str = "-";

struct Table {
    db: Connection,
    rows: usize,
    clock: i64,
}

pub(crate) struct Commits {
    table: Mutex<Option<Table>>,
    cap: usize,
}

impl Default for Commits {
    fn default() -> Self {
        Self::in_memory(CAP)
    }
}

impl crate::worktree::Git {
    pub fn keep_facts(&self, db: &Path) {
        self.commits.store(db);
    }
}

impl Commits {
    pub(crate) fn in_memory(cap: usize) -> Self {
        Self {
            table: Mutex::new(Connection::open_in_memory().ok().and_then(Table::open)),
            cap,
        }
    }

    pub(crate) fn store(&self, path: &Path) {
        let table = Connection::open(path).ok().and_then(Table::open);
        if table.is_some() {
            *self.lock() = table;
        }
    }

    pub(super) fn shape(
        &self,
        repo: &Repository,
        oid: Oid,
        reads: &mut Reads,
    ) -> Result<Option<u64>, git2::Error> {
        let fact = self.known("shape", oid, None, &mut reads.shapes, || {
            Ok(shape(repo, oid)?.map_or_else(|| NONE.to_owned(), |hash| format!("{hash:016x}")))
        })?;
        Ok(u64::from_str_radix(&fact, 16).ok())
    }

    pub(super) fn patch_id(
        &self,
        repo: &Repository,
        oid: Oid,
        reads: &mut Reads,
    ) -> Result<Option<Oid>, git2::Error> {
        let fact = self.known("patch_id", oid, None, &mut reads.patches, || {
            Ok(patch_id(repo, oid)?.map_or_else(|| NONE.to_owned(), |id| id.to_string()))
        })?;
        Ok(Oid::from_str(&fact).ok())
    }

    pub(super) fn integrated(
        &self,
        repo: &Repository,
        reads: &mut Reads,
        tip: Oid,
        target: Oid,
    ) -> Result<bool, git2::Error> {
        let mut inner = Reads::default();
        let fact = self.known(
            "integrated",
            tip,
            Some(target),
            &mut reads.integrated,
            || Ok(integrated(repo, self, &mut inner, tip, target)?.to_string()),
        )?;
        reads.patches += inner.patches;
        reads.shapes += inner.shapes;
        Ok(fact == "true")
    }

    fn known(
        &self,
        kind: &str,
        a: Oid,
        b: Option<Oid>,
        read_count: &mut usize,
        read: impl FnOnce() -> Result<String, git2::Error>,
    ) -> Result<String, git2::Error> {
        let (a, b) = (
            a.to_string(),
            b.map(|oid| oid.to_string()).unwrap_or_default(),
        );
        if let Some(table) = self.lock().as_mut()
            && let Some(value) = table.get(kind, &a, &b)
        {
            return Ok(value);
        }
        let value = read()?;
        *read_count += 1;
        if let Some(table) = self.lock().as_mut() {
            table.put(kind, &a, &b, &value, self.cap);
        }
        Ok(value)
    }

    fn lock(&self) -> MutexGuard<'_, Option<Table>> {
        self.table.lock().unwrap_or_else(|e| e.into_inner())
    }

    #[cfg(test)]
    pub(crate) fn rows(&self) -> usize {
        self.lock().as_ref().map_or(0, |table| table.rows)
    }
}

impl Table {
    fn open(db: Connection) -> Option<Self> {
        db.busy_timeout(std::time::Duration::from_secs(5)).ok()?;
        db.execute_batch(
            "PRAGMA synchronous = OFF;
             CREATE TABLE IF NOT EXISTS git_facts (
                 kind TEXT NOT NULL, a TEXT NOT NULL, b TEXT NOT NULL, value TEXT NOT NULL,
                 used INTEGER NOT NULL, PRIMARY KEY (kind, a, b)
             ) WITHOUT ROWID;
             CREATE INDEX IF NOT EXISTS git_facts_used ON git_facts (used);",
        )
        .ok()?;
        let (rows, clock) = db
            .query_row(
                "SELECT count(*), coalesce(max(used), 0) FROM git_facts",
                [],
                |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
            )
            .ok()?;
        Some(Self {
            db,
            rows: usize::try_from(rows).ok()?,
            clock,
        })
    }

    fn get(&mut self, kind: &str, a: &str, b: &str) -> Option<String> {
        let value: String = self
            .db
            .query_row(
                "SELECT value FROM git_facts WHERE kind = ?1 AND a = ?2 AND b = ?3",
                params![kind, a, b],
                |row| row.get(0),
            )
            .optional()
            .ok()??;
        self.clock += 1;
        let _ = self.db.execute(
            "UPDATE git_facts SET used = ?4 WHERE kind = ?1 AND a = ?2 AND b = ?3",
            params![kind, a, b, self.clock],
        );
        Some(value)
    }

    fn put(&mut self, kind: &str, a: &str, b: &str, value: &str, cap: usize) {
        self.clock += 1;
        match self.db.execute(
            "INSERT OR IGNORE INTO git_facts (kind, a, b, value, used) VALUES (?1, ?2, ?3, ?4, ?5)",
            params![kind, a, b, value, self.clock],
        ) {
            Ok(1) => self.rows += 1,
            _ => return,
        }
        if self.rows > cap {
            let excess = self.rows - cap;
            let _ = self.db.execute(
                "DELETE FROM git_facts WHERE (kind, a, b) IN
                 (SELECT kind, a, b FROM git_facts ORDER BY used LIMIT ?1)",
                params![i64::try_from(excess).unwrap_or(i64::MAX)],
            );
            self.rows = cap;
        }
    }
}

#[cfg(test)]
#[path = "facts_tests.rs"]
mod tests;
