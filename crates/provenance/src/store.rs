use std::path::Path;
use std::sync::Mutex;

use contracts::{Actor, ActorKind, Touch, Verb};
use rusqlite::{Connection, OptionalExtension, params};

use crate::Touches;

impl Touches {
    pub fn open(dir: &Path) -> rusqlite::Result<Self> {
        Ok(Self {
            db: Mutex::new(storage::connect(dir)?),
        })
    }

    pub fn in_memory() -> rusqlite::Result<Self> {
        Ok(Self {
            db: Mutex::new(storage::memory()?),
        })
    }

    pub fn revision(&self) -> rusqlite::Result<u64> {
        storage::revision(&*self.db()?)
    }

    pub fn record(&self, actor: &Actor, verb: Verb, item: &str) -> rusqlite::Result<()> {
        self.record_revision(actor, verb, item, None)
    }

    pub fn record_todo_read(
        &self,
        actor: &Actor,
        item: &str,
        through: u32,
    ) -> rusqlite::Result<()> {
        self.record_revision(actor, Verb::Read, item, Some(through))
    }

    pub fn sequence(&self) -> rusqlite::Result<i64> {
        self.db()?
            .query_row("SELECT COALESCE(MAX(seq), 0) FROM touches", [], |row| {
                row.get(0)
            })
    }

    pub fn todo_read(
        &self,
        actor: &Actor,
        item: &str,
    ) -> rusqlite::Result<Option<(i64, Option<u32>)>> {
        self.db()?.query_row(
            "SELECT seq, todo_revision FROM touches WHERE item = ?1 AND actor_kind = ?2 AND actor_id = ?3 AND verb = 'read' ORDER BY seq DESC LIMIT 1",
            params![item, kind_str(actor.kind), actor.id],
            |row| Ok((row.get(0)?, row.get(1)?)),
        ).optional()
    }

    fn record_revision(
        &self,
        actor: &Actor,
        verb: Verb,
        item: &str,
        revision: Option<u32>,
    ) -> rusqlite::Result<()> {
        let at = crate::now_ms();
        self.db()?.execute(
            "INSERT INTO touches (actor_kind, actor_id, actor_parent, verb, item, at, todo_revision) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
            params![kind_str(actor.kind), actor.id, actor.parent, verb_str(verb), item, at, revision],
        )?;
        Ok(())
    }

    pub fn history(&self, item: &str) -> rusqlite::Result<Vec<Touch>> {
        self.query("WHERE item = ?1", item)
    }

    pub fn touched(&self, actor_id: &str) -> rusqlite::Result<Vec<Touch>> {
        self.query("WHERE actor_id = ?1", actor_id)
    }

    fn db(&self) -> rusqlite::Result<std::sync::MutexGuard<'_, Connection>> {
        self.db.lock().map_err(|_| rusqlite::Error::InvalidQuery)
    }

    fn query(&self, filter: &str, arg: &str) -> rusqlite::Result<Vec<Touch>> {
        let db = self.db()?;
        let mut stmt = db.prepare(&format!(
            "SELECT actor_kind, actor_id, actor_parent, verb, item, at FROM touches {filter} ORDER BY seq"
        ))?;
        stmt.query_map([arg], |row| {
            Ok(Touch {
                actor: Actor {
                    kind: parse_kind(&row.get::<_, String>(0)?)?,
                    id: row.get(1)?,
                    parent: row.get(2)?,
                },
                verb: parse_verb(&row.get::<_, String>(3)?)?,
                item: row.get(4)?,
                at: row.get(5)?,
            })
        })?
        .collect()
    }
}

fn kind_str(kind: ActorKind) -> &'static str {
    match kind {
        ActorKind::User => "user",
        ActorKind::Agent => "agent",
        ActorKind::Ext => "ext",
        ActorKind::Guest => "guest",
    }
}

fn parse_kind(text: &str) -> rusqlite::Result<ActorKind> {
    match text {
        "user" => Ok(ActorKind::User),
        "agent" => Ok(ActorKind::Agent),
        "ext" => Ok(ActorKind::Ext),
        "guest" => Ok(ActorKind::Guest),
        _ => Err(unknown(0, text)),
    }
}

fn verb_str(verb: Verb) -> &'static str {
    match verb {
        Verb::Read => "read",
        Verb::Wrote => "wrote",
    }
}

fn parse_verb(text: &str) -> rusqlite::Result<Verb> {
    match text {
        "read" => Ok(Verb::Read),
        "wrote" => Ok(Verb::Wrote),
        _ => Err(unknown(3, text)),
    }
}

fn unknown(column: usize, text: &str) -> rusqlite::Error {
    rusqlite::Error::FromSqlConversionFailure(
        column,
        rusqlite::types::Type::Text,
        format!("unknown stored text {text:?}").into(),
    )
}

pub fn record_in(db: &Connection, actor: &Actor, verb: Verb, item: &str) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO touches (actor_kind, actor_id, actor_parent, verb, item, at, todo_revision) VALUES (?1, ?2, ?3, ?4, ?5, ?6, NULL)",
        params![kind_str(actor.kind), actor.id, actor.parent, verb_str(verb), item, crate::now_ms()],
    )?;
    Ok(())
}
