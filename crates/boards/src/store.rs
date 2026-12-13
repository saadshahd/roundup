use std::path::Path;

use contracts::Actor;
use contracts::board::BoardShape;
use contracts::board::BoardShapeKind;
use rpc::OpenError;
use rpc::RpcError;
use rusqlite::Connection;
use rusqlite::OptionalExtension;
use rusqlite::Transaction;
use rusqlite::TransactionBehavior;
use rusqlite::params;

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

    pub fn shapes(&self, home: &str) -> rusqlite::Result<Vec<BoardShape>> {
        let mut statement = self.db.prepare(
            "SELECT id, kind, owner, x, y, geometry, text, created_at, locked_by, locked_at
             FROM board_shapes WHERE home = ?1 ORDER BY created_at, id",
        )?;
        let shapes = statement
            .query_map([home], row_to_shape)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(shapes)
    }

    pub fn shape(&self, home: &str, id: &str) -> rusqlite::Result<Option<BoardShape>> {
        self.db
            .query_row(
                "SELECT id, kind, owner, x, y, geometry, text, created_at, locked_by, locked_at
                 FROM board_shapes WHERE home = ?1 AND id = ?2",
                params![home, id],
                row_to_shape,
            )
            .optional()
    }

    pub fn insert(&self, home: &str, shape: &BoardShape) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "INSERT OR IGNORE INTO board_shapes
                (home, id, kind, owner, x, y, geometry, text, created_at, locked_by, locked_at)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, NULL, NULL)",
            params![
                home,
                shape.id.as_str(),
                kind_text(shape.kind),
                actor_json(&shape.owner)?,
                shape.x,
                shape.y,
                serde_json::to_string(&shape.geometry).map_err(actor_json_error)?,
                shape.text.as_ref().map(|text| text.as_str()),
                shape.created_at,
            ],
        )?;
        Ok(changed == 1)
    }

    pub fn set_position(&self, home: &str, id: &str, x: f64, y: f64) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "UPDATE board_shapes SET x = ?3, y = ?4 WHERE home = ?1 AND id = ?2",
            params![home, id, x, y],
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
            "UPDATE board_shapes SET locked_by = ?3, locked_at = ?4 WHERE home = ?1 AND id = ?2",
            params![home, id, holder, locked_at],
        )?;
        Ok(changed == 1)
    }

    pub fn delete(&self, home: &str, id: &str) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "DELETE FROM board_shapes WHERE home = ?1 AND id = ?2",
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

fn kind_text(kind: BoardShapeKind) -> &'static str {
    match kind {
        BoardShapeKind::Stroke => "stroke",
        BoardShapeKind::Rect => "rect",
        BoardShapeKind::Arrow => "arrow",
        BoardShapeKind::Text => "text",
        BoardShapeKind::Dot => "dot",
    }
}

fn row_to_shape(row: &rusqlite::Row<'_>) -> rusqlite::Result<BoardShape> {
    let geometry: String = row.get(5)?;
    Ok(BoardShape {
        id: row.get::<_, String>(0)?.try_into().unwrap_or_default(),
        kind: match row.get::<_, String>(1)?.as_str() {
            "rect" => BoardShapeKind::Rect,
            "arrow" => BoardShapeKind::Arrow,
            "text" => BoardShapeKind::Text,
            "dot" => BoardShapeKind::Dot,
            _ => BoardShapeKind::Stroke,
        },
        owner: row
            .get::<_, Option<String>>(2)?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(Actor::user),
        x: row.get(3)?,
        y: row.get(4)?,
        geometry: serde_json::from_str(&geometry).unwrap_or_default(),
        text: row
            .get::<_, Option<String>>(6)?
            .and_then(|text| contracts::text::Text::new(text).ok()),
        created_at: row.get(7)?,
        locked_by: row
            .get::<_, Option<String>>(8)?
            .and_then(|text| serde_json::from_str(&text).ok()),
        locked_at: row.get(9)?,
    })
}
