use crate::Error;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use contracts::Actor;
use contracts::message::{Message, MessageKind, MessageStatus, Reason};
use rpc::OpenError;

mod wakes;

pub(crate) use receivers::SeenReceiver;

use crate::pushes::{Payload, Payloads};
use rusqlite::{Connection, OptionalExtension, params};
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::Value;
use storage::Json;
use tokio::sync::Notify;

pub(crate) type Binding = (i64, i64);

pub(crate) const TYPED_BY_HAND: u32 = 0;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct ReceiverState {
    pub attempt: i64,
    pub revision: i64,
    pub closed_revision: i64,
    pub closed: bool,
}

pub(crate) enum FirstPrompt {
    Absent,
    Reserved(String),
    Recorded { body: String, id: u32 },
    Published { body: String, id: u32 },
}

impl FirstPrompt {
    pub(crate) fn body(&self) -> Option<&str> {
        match self {
            Self::Absent => None,
            Self::Reserved(body) | Self::Recorded { body, .. } | Self::Published { body, .. } => {
                Some(body)
            }
        }
    }

    pub(crate) fn note(&self) -> Option<u32> {
        match self {
            Self::Absent | Self::Reserved(_) => None,
            Self::Recorded { id, .. } | Self::Published { id, .. } => Some(*id),
        }
    }
}

pub(crate) struct Restart {
    pub before: i64,
    pub prompt: FirstPrompt,
    pub released: Option<i64>,
}

pub(crate) struct Store {
    pub(crate) db: Connection,
    pub(crate) work: Arc<Notify>,
    depth: u32,
    pub(crate) moved: std::collections::HashMap<u32, String>,
    pub(crate) slept: std::collections::HashMap<String, i64>,
}

impl Store {
    pub(crate) fn open(dir: &Path) -> Result<Self, OpenError> {
        Ok(Self {
            db: storage::connect(dir)?,
            work: Arc::new(Notify::new()),
            depth: 0,
            moved: std::collections::HashMap::new(),
            slept: std::collections::HashMap::new(),
        })
    }

    pub(crate) fn record_sender_name(&self, agent: &str, name: &str) -> Result<(), Error> {
        self.db
            .execute(
                "INSERT INTO message_sender_names (agent, name) VALUES (?1, ?2)
             ON CONFLICT(agent) DO UPDATE SET name=excluded.name WHERE name != excluded.name",
                params![agent, name],
            )
            .map(|_| ())
            .map_err(Error::internal)
    }

    pub(crate) fn sender_name(&self, agent: &str) -> Result<String, Error> {
        self.db
            .query_row(
                "SELECT name FROM message_sender_names WHERE agent=?1",
                [agent],
                |row| row.get(0),
            )
            .optional()
            .map(|name| name.unwrap_or_else(|| "an Agent that is gone".into()))
            .map_err(Error::internal)
    }

    pub(crate) fn is_reserved(&self, agent: &str) -> Result<bool, Error> {
        self.db
            .prepare("SELECT 1 FROM message_restarts WHERE agent=? AND released IS NULL")
            .and_then(|mut q| q.exists([agent]))
            .map_err(Error::internal)
    }

    pub(crate) fn is_protected(&self, agent: &str) -> Result<bool, Error> {
        self.db
            .prepare("SELECT 1 FROM message_protection WHERE agent=?")
            .and_then(|mut q| q.exists([agent]))
            .map_err(Error::internal)
    }

    pub(crate) fn retirement(&self, agent: &str) -> Result<Option<(String, bool)>, Error> {
        self.db
            .query_row(
                "SELECT key,completed FROM message_retirements WHERE agent=?",
                [agent],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn reserve_retirement(&self, agent: &str, key: &str) -> Result<(), Error> {
        if self.is_protected(agent)? {
            return Err(Error::conflict("another operation reserved this receiver"));
        }
        self.db
            .execute(
                "INSERT INTO message_retirements(agent,key) VALUES (?,?)",
                params![agent, key],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn complete_retirement(&self, agent: &str, key: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_retirements SET completed=1 WHERE agent=? AND key=?",
                params![agent, key],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn restart(&self, agent: &str, key: &str) -> Result<Option<Restart>, Error> {
        self.db.query_row("SELECT before,prompt,note,released,published FROM message_restarts WHERE agent=? AND key=?", params![agent,key], |r| {
            let prompt: Option<String> = r.get(1)?;
            let note: Option<u32> = r.get(2)?;
            let published: bool = r.get(4)?;
            let prompt = match (prompt,note,published) {
                (None,None,false) => FirstPrompt::Absent,
                (Some(body),None,false) => FirstPrompt::Reserved(body),
                (Some(body),Some(id),false) => FirstPrompt::Recorded { body,id },
                (Some(body),Some(id),true) => FirstPrompt::Published { body,id },
                _ => return Err(rusqlite::Error::InvalidQuery),
            };
            Ok(Restart { before:r.get(0)?, prompt, released:r.get(3)? })
        }).optional().map_err(Error::internal)
    }

    pub(crate) fn reserve_restart(
        &self,
        agent: &str,
        key: &str,
        before: i64,
        prompt: Option<&str>,
    ) -> Result<(), Error> {
        if self.is_protected(agent)? {
            return Err(Error::conflict("another restart reserved this receiver"));
        }
        self.db
            .execute(
                "INSERT INTO message_restarts(agent,key,before,prompt) VALUES (?,?,?,?)",
                params![agent, key, before, prompt],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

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

    pub(crate) fn release_restart(
        &mut self,
        agent: &str,
        key: &str,
        at: Binding,
    ) -> Result<(), Error> {
        self.db.execute("UPDATE messages SET receiver_attempt=?,receiver_revision=? WHERE to_id=? AND status = 'pending'", params![at.0,at.1,agent]).map_err(Error::internal)?;
        self.set_generation(
            agent,
            ReceiverState {
                attempt: at.0,
                revision: at.1,
                closed_revision: -1,
                closed: false,
            },
        )?;
        self.db
            .execute(
                "UPDATE message_restarts SET released=? WHERE agent=? AND key=?",
                params![at.0, agent, key],
            )
            .map_err(Error::internal)
            .map(|_| ())
    }

    pub(crate) fn generation(&self, agent: &str) -> Result<Option<ReceiverState>, Error> {
        self.db.query_row("SELECT attempt, revision, closed_revision, closed FROM receiver_generations WHERE id=?", [agent], |r| Ok(ReceiverState { attempt:r.get(0)?, revision:r.get(1)?, closed_revision:r.get(2)?, closed:r.get(3)? })).optional().map_err(Error::internal)
    }

    pub(crate) fn set_generation(&self, agent: &str, state: ReceiverState) -> Result<(), Error> {
        self.db.execute("INSERT INTO receiver_generations (id,attempt,revision,closed_revision,closed) VALUES (?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET attempt=excluded.attempt,revision=excluded.revision,closed_revision=excluded.closed_revision,closed=excluded.closed", params![agent,state.attempt,state.revision,state.closed_revision,state.closed]).map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn require_generation(&self, agent: &str, binding: Binding) -> Result<(), Error> {
        if self.generation(agent)?.is_some_and(|state| {
            state.attempt == binding.0 && !state.closed && binding.1 > state.closed_revision
        }) {
            return Ok(());
        }
        Err(Error::conflict(format!(
            "{agent}: stale or stopped Status revision"
        )))
    }

    pub(crate) fn bind(&self, id: u32, binding: Binding) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE messages SET receiver_attempt=?,receiver_revision=? WHERE id=?",
                params![binding.0, binding.1, id],
            )
            .map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn bound(&self, id: u32) -> Result<Binding, Error> {
        self.db
            .query_row(
                "SELECT receiver_attempt,receiver_revision FROM messages WHERE id=?",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn atomically<T>(
        &mut self,
        f: impl FnOnce(&mut Self) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let (begin, commit, rollback) = if self.depth == 0 {
            ("BEGIN IMMEDIATE", "COMMIT", "ROLLBACK")
        } else {
            (
                "SAVEPOINT atomically",
                "RELEASE atomically",
                "ROLLBACK TO atomically; RELEASE atomically",
            )
        };
        self.db.execute_batch(begin).map_err(Error::internal)?;
        self.depth += 1;
        let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| f(self)));
        self.depth -= 1;
        let ran = ran.unwrap_or_else(|panic| {
            let _ = self.db.execute_batch(rollback);
            std::panic::resume_unwind(panic)
        });
        match ran {
            Ok(value) => {
                if let Err(err) = self.db.execute_batch(commit) {
                    let _ = self.db.execute_batch(rollback);
                    return Err(Error::internal(err));
                }
                Ok(value)
            }
            Err(err) => {
                let _ = self.db.execute_batch(rollback);
                Err(err)
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn insert(
        &self,
        from: &Actor,
        to: &str,
        kind: MessageKind,
        body: &str,
        reply_to: Option<u32>,
        status: MessageStatus,
        reason: Option<Reason>,
        at: i64,
        binding: Binding,
        payload: &Payload,
    ) -> Result<Message, Error> {
        let from_json = actor_json(from)?;
        self.db
            .execute(
                "INSERT INTO messages (from_actor, to_id, kind, body, reply_to, status, reason, at, receiver_attempt, receiver_revision, payload, rank)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11,
                     CASE WHEN ?6 = 'pending' THEN (SELECT COALESCE(MAX(rank), 0) + 1 FROM messages) ELSE 0 END)",
                params![
                    from_json,
                    to,
                    text_of(kind),
                    body,
                    reply_to,
                    text_of(status),
                    reason.map(text_of),
                    at,
                    binding.0,
                    binding.1,
                    Json(payload)
                ],
            )
            .map_err(Error::internal)?;
        let id = u32::try_from(self.db.last_insert_rowid()).map_err(Error::internal)?;
        if status == MessageStatus::Pending {
            self.work.notify_one();
        }
        self.get(id)?
            .ok_or_else(|| Error::internal("message vanished right after it was inserted"))
    }

    pub(crate) fn thread(&self, door: &str) -> Result<Vec<Message>, Error> {
        let mut thread = self.list()?;
        thread.retain(|m| m.to == door || m.from.id == door);
        Ok(thread)
    }

    pub(crate) fn delivered_to(&self, to: &str) -> Result<Vec<Message>, Error> {
        self.db
            .prepare(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages WHERE to_id = ?1 AND status = 'delivered'
                   AND json_extract(payload, '$.Digest') IS NOT NULL
                 ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map(params![to], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn payload(&self, id: u32) -> Result<Payload, Error> {
        self.db
            .prepare_cached("SELECT payload FROM messages WHERE id = ?1")
            .and_then(|mut stmt| {
                stmt.query_row([id], |row| {
                    row.get::<_, Json<Payload>>(0).map(|json| json.0)
                })
            })
            .map_err(Error::internal)
    }

    pub(crate) fn payloads(&self, messages: &[Message]) -> Result<Payloads, Error> {
        messages
            .iter()
            .map(|m| self.payload(m.id).map(|payload| (m.id, payload)))
            .collect::<Result<_, _>>()
            .map(Payloads)
    }

    pub(crate) fn get(&self, id: u32) -> Result<Option<Message>, Error> {
        self.db
            .query_row(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages WHERE id = ?1",
                [id],
                row_to_message,
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn list(&self) -> Result<Vec<Message>, Error> {
        self.db
            .prepare(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map([], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn replies(&self) -> Result<Vec<Message>, Error> {
        self.db
            .prepare(
                "SELECT id, from_actor, to_id, kind, '', reply_to, status, reason, at
                 FROM messages INDEXED BY messages_replies WHERE reply_to IS NOT NULL ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map([], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn questions_from(
        &self,
        agent: &str,
        last_only: bool,
    ) -> Result<Vec<Message>, Error> {
        let sql = if last_only {
            "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
             FROM messages INDEXED BY messages_sender_kind
             WHERE json_extract(from_actor, '$.id') = ?1 AND kind = 'question' ORDER BY id DESC LIMIT 1"
        } else {
            "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
             FROM messages INDEXED BY messages_sender_kind
             WHERE json_extract(from_actor, '$.id') = ?1 AND kind = 'question' AND reply_to IS NULL ORDER BY id"
        };
        self.db
            .prepare_cached(sql)
            .and_then(|mut stmt| stmt.query_map(params![agent], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn replies_to(&self, id: u32) -> Result<Vec<Message>, Error> {
        self.db
            .prepare_cached(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages INDEXED BY messages_reply_to WHERE reply_to = ?1 ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map(params![id], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn pending_queue(&self, to: &str, before: Binding) -> Result<Vec<Message>, Error> {
        self.db
            .prepare(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages WHERE to_id = ?1 AND status = 'pending' AND receiver_attempt = ?2 AND receiver_revision < ?3
                 ORDER BY rank ASC, id ASC",
            )
            .and_then(|mut stmt| {
                stmt.query_map(params![to, before.0, before.1], row_to_message)?
                    .collect()
            })
            .map_err(Error::internal)
    }

    pub(crate) fn pending_receivers(&self) -> Result<Vec<String>, Error> {
        self.db
            .prepare("SELECT DISTINCT to_id FROM messages WHERE status = 'pending' AND to_id != 'you' ORDER BY to_id")
            .and_then(|mut q| q.query_map([], |r| r.get(0))?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn pending_stamp(&self) -> Result<(i64, i64), Error> {
        self.db
            .query_row(
                "SELECT COUNT(*), COALESCE(SUM(id), 0) FROM messages WHERE status = 'pending'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn door_waiting(&self, with_quiet: bool) -> Result<HashMap<String, u32>, Error> {
        let column = if with_quiet { "total" } else { "unquiet" };
        self.db
            .prepare(&format!(
                "SELECT door, {column} FROM door_waiting WHERE {column} > 0"
            ))
            .and_then(|mut stmt| {
                stmt.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
                    .collect()
            })
            .map_err(Error::internal)
    }

    pub(crate) fn door_waiting_one(&self, door: &str, with_quiet: bool) -> Result<u32, Error> {
        let column = if with_quiet { "total" } else { "unquiet" };
        self.db
            .query_row(
                &format!("SELECT {column} FROM door_waiting WHERE door = ?1"),
                [door],
                |row| row.get(0),
            )
            .optional()
            .map(|count| count.unwrap_or(0))
            .map_err(Error::internal)
    }

    pub(crate) fn pending_all(&self) -> Result<Vec<Message>, Error> {
        self.db
            .prepare(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages INDEXED BY messages_pending WHERE status = 'pending' ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map([], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn last_inbox(
        &self,
        receiver: &str,
        session: &str,
        attempt: i64,
    ) -> Result<Option<Option<String>>, Error> {
        self.db
            .query_row(
                "SELECT CASE WHEN COALESCE(attempt, ?3) = ?3 THEN content END FROM message_inbox_last WHERE receiver=?1 AND session=?2",
                params![receiver, session, attempt],
                |r| r.get(0),
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn record_inbox(
        &self,
        receiver: &str,
        session: &str,
        attempt: i64,
        content: &str,
    ) -> Result<(), Error> {
        self.db.execute("INSERT INTO message_inbox_last(receiver,session,attempt,content) VALUES(?,?,?,?) ON CONFLICT(receiver,session) DO UPDATE SET attempt=excluded.attempt, content=excluded.content", params![receiver,session,attempt,content]).map_err(Error::internal)?;
        Ok(())
    }

    pub(crate) fn deliver_repeat(&mut self, id: u32) -> Result<Option<Message>, Error> {
        self.atomically(|store| {
            let changed = store.db.execute("UPDATE messages SET status='delivered',reason=? WHERE id=? AND status='pending'", params![text_of(Reason::InboxRepeat),id]).map_err(Error::internal)?;
            store.clear_flight(id)?;
            if changed == 0 { Ok(None) } else { store.get(id) }
        })
    }

    pub(crate) fn deliver_urgent(&mut self, id: u32) -> Result<Option<Message>, Error> {
        self.atomically(|store| {
            let changed = store
                .db
                .execute(
                    "UPDATE messages SET status='delivered' WHERE id=? AND status='pending'",
                    params![id],
                )
                .map_err(Error::internal)?;
            store.clear_flight(id)?;
            if changed == 0 {
                Ok(None)
            } else {
                store.get(id)
            }
        })
    }

    pub(crate) fn record_flight(&self, id: u32, prompt: u32) -> Result<Option<Message>, Error> {
        self.db
            .execute(
                "DELETE FROM message_flight WHERE message_id = ?1",
                params![id],
            )
            .map_err(Error::internal)?;
        let changed = self
            .db
            .execute(
                "INSERT INTO message_flight(message_id, prompt)
                 SELECT id, ?2 FROM messages WHERE id = ?1 AND status = 'pending'",
                params![id, prompt],
            )
            .map_err(Error::internal)?;
        if changed == 0 {
            return Ok(None);
        }
        self.get(id)
    }

    pub(crate) fn record_flight_all(&mut self, ids: &[u32]) -> Result<Option<Vec<Message>>, Error> {
        let mut partial = false;
        let prompt = ids.first().copied().unwrap_or_default();
        let marked = self.atomically(|store| {
            let mut marked = Vec::new();
            for &id in ids {
                match store.record_flight(id, prompt)? {
                    Some(message) => marked.push(message),
                    None => {
                        partial = true;
                        return Err(Error::internal("a Message is no longer pending"));
                    }
                }
            }
            Ok(marked)
        });
        match marked {
            Ok(marked) => Ok(Some(marked)),
            Err(_) if partial => Ok(None),
            Err(err) => Err(err),
        }
    }

    pub(crate) fn in_flight(&self, id: u32) -> Result<bool, Error> {
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM message_flight WHERE message_id = ?1)",
                params![id],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn typed_by_hand(&self, id: u32) -> Result<bool, Error> {
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM message_flight WHERE message_id = ?1 AND prompt = ?2)",
                params![id, TYPED_BY_HAND],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn written_in_live(&self, agent: &str, id: u32, at: Binding) -> Result<bool, Error> {
        let live = self
            .generation(agent)?
            .is_some_and(|state| state.attempt == at.0 && !state.closed);
        if !live || self.bound(id)?.0 != at.0 {
            return Ok(false);
        }
        self.db
            .query_row(
                "SELECT NOT EXISTS(SELECT 1 FROM messages earlier, messages this
                 WHERE this.id = ?1 AND earlier.id < this.id AND earlier.to_id = this.to_id
                   AND earlier.status = 'delivered' AND earlier.body = this.body)",
                params![id],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn clear_flights_to(&self, to: &str) -> Result<(), Error> {
        self.db
            .execute(
                "DELETE FROM message_flight
                 WHERE EXISTS (SELECT 1 FROM messages
                               WHERE messages.id = message_flight.message_id AND to_id = ?1)",
                params![to],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn resend(&self, id: u32) -> Result<bool, Error> {
        let first = self
            .db
            .execute(
                "INSERT OR IGNORE INTO message_resent (message_id) VALUES (?1)",
                params![id],
            )
            .map_err(Error::internal)?
            == 1;
        if first {
            self.clear_flight(id)?;
        }
        Ok(first)
    }

    pub(crate) fn mark_urgent(&self, id: u32) -> Result<(), Error> {
        self.db
            .execute(
                "INSERT OR IGNORE INTO message_urgent (message_id) VALUES (?1)",
                params![id],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn pending_urgent(&self) -> Result<Vec<u32>, Error> {
        let mut statement = self
            .db
            .prepare(
                "SELECT u.message_id FROM message_urgent u JOIN messages m ON m.id = u.message_id
                 WHERE m.status = 'pending' ORDER BY u.message_id",
            )
            .map_err(Error::internal)?;
        statement
            .query_map([], |row| row.get(0))
            .map_err(Error::internal)?
            .collect::<Result<_, _>>()
            .map_err(Error::internal)
    }

    pub(crate) fn resent(&self, id: u32) -> Result<bool, Error> {
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM message_resent WHERE message_id = ?1)",
                params![id],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn clear_flight(&self, id: u32) -> Result<(), Error> {
        self.db
            .execute(
                "DELETE FROM message_flight WHERE message_id = ?1",
                params![id],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn confirm_flight(
        &mut self,
        agent: &str,
        ids: &[u32],
    ) -> Result<(Vec<Message>, bool), Error> {
        self.atomically(|store| {
            let mut confirmed = Vec::new();
            let mut repeated = !ids.is_empty();
            for &id in ids {
                let message = store.get(id)?.filter(|m| m.to == agent);
                let Some(message) = message else {
                    repeated = false;
                    continue;
                };
                if message.status == MessageStatus::Delivered {
                    continue;
                }
                repeated = false;
                let changed = store
                    .db
                    .execute(
                        "UPDATE messages SET status = 'delivered', reason = NULL
                         WHERE id = ?1 AND status = 'pending'",
                        params![id],
                    )
                    .map_err(Error::internal)?;
                store.clear_flight(id)?;
                if changed == 1 {
                    confirmed.push(store.get(id)?.ok_or_else(|| {
                        Error::internal("message vanished right after it was updated")
                    })?);
                }
            }
            Ok((confirmed, repeated))
        })
    }

    pub(crate) fn list_pending_to(&self, to: &str) -> Result<Vec<Message>, Error> {
        self.db
            .prepare(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages WHERE to_id = ?1 AND status = 'pending' ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map(params![to], row_to_message)?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn drop_all_pending(
        &mut self,
        to: &str,
        reason: Reason,
        through: Binding,
        gone: fn(&[Message]) -> Vec<u32>,
        keep: Option<Option<Binding>>,
        notes_wait: bool,
    ) -> Result<Vec<Message>, Error> {
        let mut dropped = Vec::new();
        let mut open = Vec::new();
        for message in self.list_pending_to(to)? {
            if self.bound(message.id)? <= through {
                open.push(message);
            }
        }
        let to_drop = gone(&open);
        for message in open {
            if !to_drop.contains(&message.id) {
                continue;
            }
            let note =
                notes_wait && message.kind == MessageKind::Note && message.from == Actor::daemon();
            if let Some(rebind) = keep
                && (note || self.in_flight(message.id)?)
            {
                if let Some(at) = rebind {
                    self.bind(message.id, at)?;
                    self.clear_flight(message.id)?;
                }
                continue;
            }
            let changed = self
                .db
                .execute(
                    "UPDATE messages SET status = 'dropped', reason = ?2
                     WHERE id = ?1 AND status = 'pending'",
                    params![message.id, text_of(reason)],
                )
                .map_err(Error::internal)?;
            if changed == 1 {
                dropped.push(self.get(message.id)?.ok_or_else(|| {
                    Error::internal("message vanished right after it was updated")
                })?);
            }
        }
        Ok(dropped)
    }

    pub(crate) fn count_open(&self, to: &str) -> Result<u32, Error> {
        self.db
            .query_row(
                "SELECT COUNT(*) FROM messages WHERE to_id = ?1 AND status = 'pending'
                   AND json_extract(payload, '$.Digest') IS NULL
                   AND json_extract(payload, '$.Wake') IS NULL",
                params![to],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

    pub(crate) fn drop_replaced_by(&self, from: &Actor, to: &str) -> Result<Option<u32>, Error> {
        let id: Option<u32> = self
            .db
            .query_row(
                "SELECT id FROM messages
                 WHERE to_id = ?1 AND from_actor = ?2 AND status = 'pending'
                   AND id NOT IN (SELECT message_id FROM message_flight)
                   AND json_extract(payload, '$.Digest') IS NULL
                   AND json_extract(payload, '$.Wake') IS NULL
                 ORDER BY kind = 'question', id LIMIT 1",
                params![to, actor_json(from)?],
                |row| row.get(0),
            )
            .optional()
            .map_err(Error::internal)?;
        let Some(id) = id else { return Ok(None) };
        self.db
            .execute(
                "UPDATE messages SET status = 'dropped', reason = ?2 WHERE id = ?1 AND status = 'pending'",
                params![id, text_of(Reason::Replaced)],
            )
            .map_err(Error::internal)?;
        Ok(Some(id))
    }

    fn last_inbox_message(
        &self,
        to: &str,
        attempt: i64,
        except: Option<u32>,
    ) -> Result<Option<Message>, Error> {
        let user = actor_json(&Actor::user())?;
        self.db
            .query_row(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages
                 WHERE to_id = ?1 AND status IN ('pending', 'delivered')
                   AND receiver_attempt = ?2 AND from_actor != ?3 AND (?4 IS NULL OR id != ?4)
                 ORDER BY rank DESC, id DESC LIMIT 1",
                params![to, attempt, user, except],
                row_to_message,
            )
            .optional()
            .map_err(Error::internal)
    }

    pub(crate) fn is_inbox_repeat(
        &self,
        from: &Actor,
        to: &str,
        body: &str,
        attempt: i64,
        except: Option<u32>,
    ) -> Result<bool, Error> {
        if from.kind == contracts::ActorKind::User || to == Actor::user().id {
            return Ok(false);
        }
        Ok(self
            .last_inbox_message(to, attempt, except)?
            .is_some_and(|last| last.from == *from && last.body == body))
    }

    pub(crate) fn open_digests(&self, to: &str) -> Result<Vec<(Message, Payload)>, Error> {
        let open: Vec<Message> = self
            .db
            .prepare(
                "SELECT id, from_actor, to_id, kind, body, reply_to, status, reason, at
                 FROM messages WHERE to_id = ?1 AND status = 'pending'
                   AND json_extract(payload, '$.Digest') IS NOT NULL
                 ORDER BY id",
            )
            .and_then(|mut stmt| stmt.query_map(params![to], row_to_message)?.collect())
            .map_err(Error::internal)?;
        open.into_iter()
            .map(|m| self.payload(m.id).map(|payload| (m, payload)))
            .collect()
    }

    pub(crate) fn drop_answered(&self, id: u32) -> Result<bool, Error> {
        let changed = self
            .db
            .execute(
                "UPDATE messages SET status = 'dropped', reason = ?2 WHERE id = ?1 AND status = 'pending'",
                params![id, text_of(Reason::Replaced)],
            )
            .map_err(Error::internal)?;
        Ok(changed == 1)
    }

    pub(crate) fn drop_merged(&self, id: u32) -> Result<bool, Error> {
        let changed = self
            .db
            .execute(
                "UPDATE messages SET status = 'dropped', reason = 'merged'
                 WHERE id = ?1 AND status = 'pending'",
                params![id],
            )
            .map_err(Error::internal)?;
        Ok(changed == 1)
    }
}

mod receivers;

#[cfg(test)]
thread_local! { static MATERIALIZED: std::cell::Cell<usize> = const { std::cell::Cell::new(0) }; }

fn row_to_message(row: &rusqlite::Row<'_>) -> rusqlite::Result<Message> {
    #[cfg(test)]
    MATERIALIZED.set(MATERIALIZED.get() + 1);
    let from: String = row.get(1)?;
    Ok(Message {
        id: row.get(0)?,
        from: serde_json::from_str(&from).map_err(|err| {
            rusqlite::Error::FromSqlConversionFailure(1, rusqlite::types::Type::Text, Box::new(err))
        })?,
        to: row.get(2)?,
        kind: from_text(3, &row.get::<_, String>(3)?)?,
        body: row.get(4)?,
        reply_to: row.get(5)?,
        status: from_text(6, &row.get::<_, String>(6)?)?,
        reason: row
            .get::<_, Option<String>>(7)?
            .map(|text| from_text(7, &text))
            .transpose()?,
        waiting: None,
        resent: false,
        at: row.get(8)?,
    })
}

pub(crate) fn text_of(value: impl Serialize) -> String {
    match serde_json::to_value(value) {
        Ok(Value::String(text)) => text,
        other => unreachable!("a contract enum is a string on the wire: {other:?}"),
    }
}

fn from_text<T: DeserializeOwned>(column: usize, text: &str) -> rusqlite::Result<T> {
    serde_json::from_value(Value::String(text.to_owned())).map_err(|err| {
        rusqlite::Error::FromSqlConversionFailure(
            column,
            rusqlite::types::Type::Text,
            Box::new(err),
        )
    })
}

fn actor_json(actor: &Actor) -> Result<String, Error> {
    serde_json::to_string(actor).map_err(Error::internal)
}

#[cfg(test)]
mod tests;
