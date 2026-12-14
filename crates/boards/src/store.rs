use std::path::Path;

use contracts::Actor;
use contracts::board::BoardItem;
use rpc::OpenError;
use rpc::RpcError;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::Transaction;
use rusqlite::TransactionBehavior;
use rusqlite::params;
use serde_json::Value;

pub struct Store {
    pub(crate) db: Connection,
}

impl Store {
    pub fn open(dir: &Path) -> Result<Self, OpenError> {
        Ok(Self {
            db: storage::connect(dir)?,
        })
    }

    pub fn atomically<T>(
        &self,
        work: impl FnOnce(&Transaction) -> Result<T, RpcError>,
    ) -> Result<T, RpcError> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(RpcError::internal)?;
        let out = work(&tx)?;
        tx.commit().map_err(RpcError::internal)?;
        Ok(out)
    }

    pub fn revision(&self, home: &str) -> rusqlite::Result<u64> {
        Ok(self
            .db
            .query_row(
                "SELECT revision FROM board_revisions WHERE home = ?1",
                [home],
                |row| row.get::<_, i64>(0),
            )
            .optional()?
            .map_or(1, |revision| u64::try_from(revision).unwrap_or(1)))
    }

    pub fn set_revision(&self, home: &str, revision: u64) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO board_revisions (home, revision) VALUES (?1, ?2)
             ON CONFLICT(home) DO UPDATE SET revision = ?2",
            params![home, i64::try_from(revision).unwrap_or(i64::MAX)],
        )?;
        Ok(())
    }

    pub fn items(&self, home: &str) -> rusqlite::Result<Vec<BoardItem>> {
        let mut statement = self.db.prepare(
            "SELECT id, owner, element, created_at, locked_by, locked_at
             FROM board_elements WHERE home = ?1 ORDER BY created_at, id",
        )?;
        let items = statement
            .query_map([home], row_to_item)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(items)
    }

    pub fn item(&self, home: &str, id: &str) -> rusqlite::Result<Option<BoardItem>> {
        self.db
            .query_row(
                "SELECT id, owner, element, created_at, locked_by, locked_at
                 FROM board_elements WHERE home = ?1 AND id = ?2",
                params![home, id],
                row_to_item,
            )
            .optional()
    }

    pub fn insert(&self, home: &str, item: &BoardItem) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "INSERT OR IGNORE INTO board_elements
                (home, id, owner, element, created_at, locked_by, locked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, NULL, NULL)",
            params![
                home,
                item.id.as_str(),
                actor_json(&item.owner)?,
                item.element.to_string(),
                item.created_at,
            ],
        )?;
        Ok(changed == 1)
    }

    pub fn set_element(&self, home: &str, id: &str, element: &Value) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "UPDATE board_elements SET element = ?3 WHERE home = ?1 AND id = ?2",
            params![home, id, element.to_string()],
        )?;
        Ok(changed == 1)
    }

    pub fn set_lock(
        &self,
        home: &str,
        id: &str,
        locked_by: Option<&Actor>,
        locked_at: Option<i64>,
    ) -> rusqlite::Result<bool> {
        let holder = locked_by.map(actor_json).transpose()?;
        let changed = self.db.execute(
            "UPDATE board_elements SET locked_by = ?3, locked_at = ?4 WHERE home = ?1 AND id = ?2",
            params![home, id, holder, locked_at],
        )?;
        Ok(changed == 1)
    }

    pub fn delete(&self, home: &str, id: &str) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "DELETE FROM board_elements WHERE home = ?1 AND id = ?2",
            params![home, id],
        )?;
        Ok(changed == 1)
    }
}

fn actor_json(actor: &Actor) -> rusqlite::Result<String> {
    serde_json::to_string(actor).map_err(actor_json_error)
}

fn actor_json_error(err: serde_json::Error) -> rusqlite::Error {
    rusqlite::Error::ToSqlConversionFailure(Box::new(err))
}

fn row_to_item(row: &rusqlite::Row<'_>) -> rusqlite::Result<BoardItem> {
    Ok(BoardItem {
        id: row.get::<_, String>(0)?.try_into().unwrap_or_default(),
        owner: row
            .get::<_, Option<String>>(1)?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(Actor::user),
        element: serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default(),
        created_at: row.get(3)?,
        locked_by: row
            .get::<_, Option<String>>(4)?
            .and_then(|text| serde_json::from_str(&text).ok()),
        locked_at: row.get(5)?,
    })
}
