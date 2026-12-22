use contracts::todo::Todo;
use contracts::{Actor, ActorKind, EventData};
use rpc::Ctx;
use rusqlite::{OptionalExtension, params};

use super::Todos;
use crate::error::Error;
use crate::store::{Store, creator_json, parse_creator};

pub const LEASE_MS: u64 = 10 * 60 * 1000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Lease {
    pub todo: u32,
    pub hold: u64,
    pub holder: Actor,
    pub handed_by: Actor,
    pub idle_ms: u64,
}

pub trait Judge {
    fn connected(&self, holder: &Actor) -> bool;
    fn report_waits(&self, lease: &Lease) -> bool;
}

#[derive(Clone, Debug, PartialEq)]
pub struct Lapsed {
    pub todo: Todo,
    pub hold: u64,
    pub holder: Actor,
}

const VALID: &str = "SELECT l.todo, l.hold, l.holder, l.handed_by, l.idle_ms FROM todo_lease l
    JOIN todos t ON t.id = l.todo WHERE t.done = 0 AND t.owner = l.holder";

fn read(row: &rusqlite::Row<'_>) -> rusqlite::Result<Lease> {
    let parse = |at: usize| -> rusqlite::Result<Actor> {
        parse_creator(&row.get::<_, String>(at)?).map_err(|e| {
            rusqlite::Error::FromSqlConversionFailure(at, rusqlite::types::Type::Text, Box::new(e))
        })
    };
    Ok(Lease {
        todo: row.get(0)?,
        hold: u64::try_from(row.get::<_, i64>(1)?).unwrap_or(0),
        holder: parse(2)?,
        handed_by: parse(3)?,
        idle_ms: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(0),
    })
}

impl Store {
    pub(crate) fn lease(&self, todo: u32) -> Result<Option<Lease>, Error> {
        Ok(self
            .db
            .query_row(&format!("{VALID} AND l.todo = ?1"), [todo], read)
            .optional()?)
    }

    pub(crate) fn leases(&self) -> Result<Vec<Lease>, Error> {
        self.db
            .execute("DELETE FROM todo_lease WHERE todo NOT IN (SELECT l.todo FROM todo_lease l JOIN todos t ON t.id = l.todo WHERE t.done = 0 AND t.owner = l.holder)", [])?;
        let mut stmt = self.db.prepare(&format!("{VALID} ORDER BY l.hold"))?;
        let rows = stmt.query_map([], read)?;
        Ok(rows.collect::<Result<_, _>>()?)
    }

    pub(crate) fn rehold(
        &self,
        todo: u32,
        owner: Option<&Actor>,
        handed_by: &Actor,
    ) -> Result<(), Error> {
        self.db
            .execute("DELETE FROM todo_lease WHERE todo = ?1", [todo])?;
        if let Some(holder) = owner.filter(|owner| owner.kind == ActorKind::Ext) {
            self.db.execute(
                "INSERT INTO todo_lease(todo, holder, handed_by) VALUES (?1, ?2, ?3)",
                params![todo, creator_json(holder)?, creator_json(handed_by)?],
            )?;
        }
        Ok(())
    }

    pub(crate) fn set_idle(&self, todo: u32, idle_ms: u64) -> Result<(), Error> {
        self.db.execute(
            "UPDATE todo_lease SET idle_ms = ?2 WHERE todo = ?1",
            params![todo, i64::try_from(idle_ms).unwrap_or(i64::MAX)],
        )?;
        Ok(())
    }
}

impl Todos {
    pub fn lease(&self, id: u32) -> Result<Option<Lease>, Error> {
        self.store()?.lease(id)
    }

    pub fn leases(&self) -> Result<Vec<Lease>, Error> {
        self.store()?.leases()
    }

    pub fn advance(
        &self,
        ctx: &Ctx,
        elapsed_ms: u64,
        judge: &dyn Judge,
    ) -> Result<Vec<Lapsed>, Error> {
        let store = self.store()?;
        let mut lapsed = Vec::new();
        for lease in store.leases()? {
            let idle = if judge.connected(&lease.holder) {
                0
            } else {
                lease.idle_ms.saturating_add(elapsed_ms)
            };
            if idle < LEASE_MS {
                store.set_idle(lease.todo, idle)?;
            } else if judge.report_waits(&lease) {
                store.set_idle(lease.todo, 0)?;
            } else {
                let todo = store.set_owner(
                    lease.todo,
                    Some(&lease.handed_by),
                    None,
                    ctx.touches.sequence()?,
                    &ctx.actor,
                )?;
                ctx.emit(EventData::TodoUpdated(todo.clone().into()));
                lapsed.push(Lapsed {
                    todo,
                    hold: lease.hold,
                    holder: lease.holder,
                });
            }
        }
        Ok(lapsed)
    }
}
