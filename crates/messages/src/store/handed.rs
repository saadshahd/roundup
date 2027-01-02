use contracts::message::TranscriptEnd;
use rusqlite::{OptionalExtension, params};

use crate::Error;

use super::Store;

pub(crate) struct Handed {
    pub(crate) id: u32,
    pub(crate) attempt: i64,
    pub(crate) turn: String,
    pub(crate) asked_at: i64,
    pub(crate) transcript: Option<TranscriptEnd>,
}

pub(crate) struct TypedAfter {
    pub(crate) id: u32,
    pub(crate) end: TranscriptEnd,
    pub(crate) by_hand: bool,
}

const COLUMNS: &str = "message_id, attempt, turn, asked_at, transcript, transcript_bytes";

fn row_to_handed(row: &rusqlite::Row<'_>) -> rusqlite::Result<Handed> {
    Ok(Handed {
        id: row.get(0)?,
        attempt: row.get(1)?,
        turn: row.get(2)?,
        asked_at: row.get(3)?,
        transcript: match (row.get(4)?, row.get(5)?) {
            (Some(path), Some(bytes)) => Some(TranscriptEnd { path, bytes }),
            _ => None,
        },
    })
}

impl Store {
    pub(crate) fn record_handed(
        &mut self,
        ids: &[u32],
        attempt: i64,
        turn: &str,
        asked_at: i64,
        transcript: Option<&TranscriptEnd>,
    ) -> Result<bool, Error> {
        self.atomically(|store| {
            if store.record_flight_all(ids)?.is_none() {
                return Ok(false);
            }
            for id in ids {
                store
                    .db
                    .execute(
                        "INSERT OR REPLACE INTO message_handed(
                             message_id, attempt, turn, asked_at, transcript, transcript_bytes)
                         VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            id,
                            attempt,
                            turn,
                            asked_at,
                            transcript.map(|end| &end.path),
                            transcript.map(|end| end.bytes)
                        ],
                    )
                    .map_err(Error::internal)?;
            }
            Ok(true)
        })
    }

    pub(crate) fn record_typed_after(
        &mut self,
        ids: &[u32],
        end: &TranscriptEnd,
    ) -> Result<(), Error> {
        self.atomically(|store| {
            store
                .db
                .execute(
                    "DELETE FROM message_typed_after WHERE message_id NOT IN
                         (SELECT id FROM messages WHERE status = 'pending')",
                    [],
                )
                .map_err(Error::internal)?;
            for id in ids {
                store
                    .db
                    .execute(
                        "INSERT INTO message_typed_after(message_id, transcript, transcript_bytes)
                         VALUES (?1, ?2, ?3)
                         ON CONFLICT(message_id) DO UPDATE
                         SET transcript = excluded.transcript,
                             transcript_bytes = excluded.transcript_bytes
                         WHERE transcript <> excluded.transcript",
                        params![id, end.path, end.bytes],
                    )
                    .map_err(Error::internal)?;
            }
            Ok(())
        })
    }

    pub(crate) fn typed_after(&self, agent: &str) -> Result<Vec<TypedAfter>, Error> {
        self.db
            .prepare(
                "SELECT message_id, transcript, transcript_bytes, by_hand
                 FROM message_typed_after JOIN messages ON id = message_id
                 WHERE to_id = ?1 AND status = 'pending'
                 ORDER BY message_id",
            )
            .and_then(|mut stmt| {
                stmt.query_map([agent], |row| {
                    Ok(TypedAfter {
                        id: row.get(0)?,
                        end: TranscriptEnd {
                            path: row.get(1)?,
                            bytes: row.get(2)?,
                        },
                        by_hand: row.get(3)?,
                    })
                })?
                .collect()
            })
            .map_err(Error::internal)
    }

    pub(crate) fn handed(&self, id: u32) -> Result<Option<Handed>, Error> {
        self.db
            .query_row(
                &format!("SELECT {COLUMNS} FROM message_handed WHERE message_id = ?1"),
                [id],
                row_to_handed,
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn handed_to(&self, agent: &str) -> Result<Vec<Handed>, Error> {
        self.db
            .prepare(&format!(
                "SELECT {COLUMNS} FROM message_handed JOIN messages ON id = message_id
                 WHERE to_id = ?1 AND status = 'pending' ORDER BY message_id"
            ))
            .and_then(|mut stmt| stmt.query_map([agent], row_to_handed)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn forget_handed(&self, id: u32) -> Result<(), Error> {
        self.db
            .execute("DELETE FROM message_handed WHERE message_id = ?1", [id])
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn hand_again(&mut self, id: u32) -> Result<bool, Error> {
        self.atomically(|store| {
            store.forget_handed(id)?;
            store.resend(id)
        })
    }

    pub(crate) fn take_back(&mut self, id: u32) -> Result<(), Error> {
        self.atomically(|store| {
            store.clear_flight(id)?;
            store.forget_handed(id)
        })
    }
}
