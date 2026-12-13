use contracts::message::{Delivery, Route};
use rusqlite::{OptionalExtension, params};

use super::{Store, from_text, text_of};
use crate::error::Error;

impl Store {
    pub(crate) fn set_route(
        &self,
        from: &str,
        to: &str,
        delivery: Delivery,
        set_by: &str,
    ) -> Result<(), Error> {
        self.db
            .execute(
                "INSERT INTO routes (from_id, to_id, delivery, set_by) VALUES (?1, ?2, ?3, ?4)
                 ON CONFLICT(from_id, to_id) DO UPDATE SET
                     delivery = excluded.delivery, set_by = excluded.set_by",
                params![from, to, text_of(delivery), set_by],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn route_set_by_agent(&self, from: &str, to: &str) -> Result<bool, Error> {
        self.db
            .query_row(
                "SELECT set_by FROM routes WHERE from_id = ?1 AND to_id = ?2",
                params![from, to],
                |row| Ok(row.get::<_, String>(0)? == "agent"),
            )
            .optional()
            .map(|set| set.unwrap_or(false))
            .map_err(Error::internal)
    }

    pub(crate) fn get_route(&self, from: &str, to: &str) -> Result<Option<Delivery>, Error> {
        self.db
            .query_row(
                "SELECT delivery FROM routes WHERE from_id = ?1 AND to_id = ?2",
                params![from, to],
                |row| from_text(0, &row.get::<_, String>(0)?),
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn list_routes(&self) -> Result<Vec<Route>, Error> {
        self.db
            .prepare("SELECT from_id, to_id, delivery FROM routes ORDER BY from_id, to_id")
            .and_then(|mut stmt| {
                stmt.query_map([], |row| {
                    Ok(Route {
                        from: row.get(0)?,
                        to: row.get(1)?,
                        delivery: from_text(2, &row.get::<_, String>(2)?)?,
                    })
                })?
                .collect()
            })
            .map_err(Error::internal)
    }
}
