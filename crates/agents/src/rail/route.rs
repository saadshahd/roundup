use super::*;
use crate::auto_route::Outcomes;
use crate::models::History;

impl Rail {
    pub(crate) fn mark_exhausted(
        &mut self,
        engine: &str,
        model: &str,
        until: i64,
    ) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO route_exhausted (engine, model, until) VALUES (?1, ?2, ?3)
             ON CONFLICT (engine, model) DO UPDATE SET until = max(until, ?3)",
            params![engine, model, until],
        )?;
        Ok(())
    }

    pub(crate) fn record_outcome(
        &mut self,
        engine: &str,
        model: &str,
        class: &str,
        passed: bool,
    ) -> Result<(), StoreError> {
        self.db.execute(
            "INSERT INTO route_outcomes (engine, model, class, passes, runs) VALUES (?1, ?2, ?3, ?4, 1)
             ON CONFLICT (engine, model, class) DO UPDATE SET passes = passes + ?4, runs = runs + 1",
            params![engine, model, class, i64::from(passed)],
        )?;
        Ok(())
    }

    pub(crate) fn route_history(&self, class: &str, now: i64) -> Result<History, StoreError> {
        let mut exhausted = self
            .db
            .prepare("SELECT engine, model, until FROM route_exhausted WHERE until > ?")?;
        let exhausted = exhausted
            .query_map([now], |row| Ok(((row.get(0)?, row.get(1)?), row.get(2)?)))?
            .collect::<Result<_, _>>()?;
        let mut outcomes = self
            .db
            .prepare("SELECT engine, model, passes, runs FROM route_outcomes WHERE class = ?")?;
        let outcomes = outcomes
            .query_map([class], |row| {
                Ok((
                    (row.get(0)?, row.get(1)?),
                    Outcomes {
                        passes: row.get(2)?,
                        runs: row.get(3)?,
                    },
                ))
            })?
            .collect::<Result<_, _>>()?;
        Ok(History {
            exhausted,
            outcomes,
        })
    }
}
