use rusqlite::params;

use super::Store;
use crate::Error;

impl Store {
    pub(crate) fn end_restart(&self, agent: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_restarts SET released=-1 WHERE agent=? AND released IS NULL",
                [agent],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn record_restart_note(&self, agent: &str, key: &str, id: u32) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_restarts SET note=? WHERE agent=? AND key=?",
                params![id, agent, key],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn publish_restart_note(&self, agent: &str, key: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_restarts SET published=1 WHERE agent=? AND key=?",
                params![agent, key],
            )
            .map_err(Error::internal)?;
        Ok(())
    }
}
