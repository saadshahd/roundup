use rusqlite::params;

use crate::Error;

use super::{ENDED, Store};

impl Store {
    pub(crate) fn hold_restart_again(&self, agent: &str, key: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_restarts SET released=NULL WHERE agent=? AND key=? AND released=?",
                params![agent, key, ENDED],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn end_restart(&self, agent: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_restarts SET released=? WHERE agent=? AND released IS NULL",
                params![ENDED, agent],
            )
            .map_err(Error::internal)?;
        self.carry_pending(agent)
    }

    pub(crate) fn carry_pending(&self, agent: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE messages SET receiver_attempt=g.attempt, receiver_revision=0
                 FROM receiver_generations g
                 WHERE g.id=?1 AND to_id=?1 AND status='pending' AND receiver_attempt<g.attempt",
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
