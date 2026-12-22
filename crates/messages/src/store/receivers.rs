use std::collections::HashMap;

use rusqlite::Row;

use super::{ReceiverState, Store};
use crate::error::Error;

pub(crate) struct SeenReceiver {
    pub name: Option<String>,
    pub state: Option<ReceiverState>,
    pub reserved: bool,
    pub retiring: bool,
    pub pending: bool,
    pub pending_bound: bool,
}

fn state_at(row: &Row<'_>, first: usize) -> rusqlite::Result<Option<ReceiverState>> {
    let Some(attempt) = row.get(first)? else {
        return Ok(None);
    };
    Ok(Some(ReceiverState {
        attempt,
        revision: row.get(first + 1)?,
        closed_revision: row.get(first + 2)?,
        closed: row.get(first + 3)?,
    }))
}

impl Store {
    pub(crate) fn open_receivers(&self) -> Result<Vec<(String, Option<ReceiverState>)>, Error> {
        self.db
            .prepare_cached(
                "SELECT ids.id, g.attempt, g.revision, g.closed_revision, g.closed
                 FROM (SELECT id FROM receiver_generations WHERE closed_revision < 9223372036854775807
                       UNION
                       SELECT agent FROM message_restarts WHERE released IS NULL
                       UNION
                       SELECT to_id FROM messages WHERE status = 'pending' AND to_id != 'you'
                       UNION
                       SELECT to_id FROM message_flight JOIN messages ON messages.id = message_id) ids
                 LEFT JOIN receiver_generations g ON g.id = ids.id",
            )
            .and_then(|mut q| {
                q.query_map([], |row| Ok((row.get(0)?, state_at(row, 1)?)))?
                    .collect()
            })
            .map_err(Error::internal)
    }

    pub(crate) fn seen_receivers(
        &self,
        ids: &[&str],
    ) -> Result<HashMap<String, SeenReceiver>, Error> {
        let ids = serde_json::to_string(ids).map_err(Error::internal)?;
        self.db
            .prepare_cached(
                "SELECT ids.value, n.name,
                   EXISTS(SELECT 1 FROM message_restarts WHERE agent = ids.value AND released IS NULL),
                   EXISTS(SELECT 1 FROM message_retirements WHERE agent = ids.value),
                   EXISTS(SELECT 1 FROM messages WHERE to_id = ids.value AND status = 'pending'),
                   EXISTS(SELECT 1 FROM messages WHERE to_id = ids.value AND status = 'pending'
                          AND receiver_attempt = g.attempt AND receiver_revision != 0),
                   g.attempt, g.revision, g.closed_revision, g.closed
                 FROM json_each(?1) ids
                 LEFT JOIN receiver_generations g ON g.id = ids.value
                 LEFT JOIN message_sender_names n ON n.agent = ids.value",
            )
            .and_then(|mut q| {
                q.query_map([ids], |row| {
                    Ok((
                        row.get(0)?,
                        SeenReceiver {
                            name: row.get(1)?,
                            reserved: row.get(2)?,
                            retiring: row.get(3)?,
                            pending: row.get(4)?,
                            pending_bound: row.get(5)?,
                            state: state_at(row, 6)?,
                        },
                    ))
                })?
                .collect()
            })
            .map_err(Error::internal)
    }
}
