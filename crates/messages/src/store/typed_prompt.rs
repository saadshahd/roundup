use contracts::Actor;
use contracts::message::{MessageKind, MessageStatus, TranscriptEnd};
use rusqlite::params;
use storage::Json;

use crate::Error;
use crate::pushes::Payload;

use super::{Binding, Store, TYPED_BY_HAND, actor_json};

impl Store {
    pub(crate) fn record_typed_prompt(
        &self,
        from: &Actor,
        to: &str,
        body: &str,
        at: i64,
        binding: Binding,
        end: Option<&TranscriptEnd>,
    ) -> Result<(), Error> {
        self.db
            .execute(
                "INSERT OR REPLACE INTO message_typed_prompt(
                     from_actor, to_id, body, at, receiver_attempt, receiver_revision,
                     transcript, transcript_bytes)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![
                    actor_json(from)?,
                    to,
                    body,
                    at,
                    binding.0,
                    binding.1,
                    end.map(|end| &end.path),
                    end.map(|end| end.bytes)
                ],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn typed_prompts(&self, to: &str) -> Result<Vec<String>, Error> {
        self.db
            .prepare("SELECT body FROM message_typed_prompt WHERE to_id = ?1 AND taken = 0")
            .and_then(|mut rows| rows.query_map([to], |row| row.get(0))?.collect())
            .map_err(Error::internal)
    }

    pub(crate) fn take_typed_prompt(&self, to: &str, body: &str) -> Result<(), Error> {
        self.db
            .execute(
                "UPDATE message_typed_prompt SET taken = 1 WHERE to_id = ?1 AND body = ?2",
                [to, body],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn forget_typed_prompt(
        &self,
        from: &Actor,
        to: &str,
        body: &str,
    ) -> Result<(), Error> {
        self.db
            .execute(
                "DELETE FROM message_typed_prompt
                 WHERE from_actor = ?1 AND to_id = ?2 AND body = ?3",
                [&actor_json(from)?, to, body],
            )
            .map(drop)
            .map_err(Error::internal)
    }

    pub(crate) fn recover_typed_prompts(&mut self) -> Result<Vec<u32>, Error> {
        self.atomically(|store| {
            let left = store
                .db
                .prepare(
                    "SELECT from_actor, to_id, body, at, receiver_attempt, receiver_revision, taken
                     FROM message_typed_prompt ORDER BY at",
                )
                .and_then(|mut rows| {
                    rows.query_map([], |row| {
                        Ok((
                            row.get::<_, Json<Actor>>(0)?.0,
                            row.get::<_, String>(1)?,
                            row.get::<_, String>(2)?,
                            row.get(3)?,
                            (row.get(4)?, row.get(5)?),
                            row.get(6)?,
                        ))
                    })?
                    .collect::<Result<Vec<_>, _>>()
                })
                .map_err(Error::internal)?;
            let mut ids = Vec::with_capacity(left.len());
            for (from, to, body, at, binding, taken) in left {
                let id = if taken {
                    store.insert_note(&from, &to, &body, MessageStatus::Delivered, at, binding)?
                } else {
                    store.hold_typed_prompt(&from, &to, &body, at, binding)?
                };
                store.forget_typed_prompt(&from, &to, &body)?;
                ids.push(id);
            }
            Ok(ids)
        })
    }

    pub(crate) fn hold_typed_prompt(
        &mut self,
        from: &Actor,
        to: &str,
        body: &str,
        at: i64,
        binding: Binding,
    ) -> Result<u32, Error> {
        self.atomically(|store| {
            let id = store.insert_note(from, to, body, MessageStatus::Pending, at, binding)?;
            store.record_flight(id, TYPED_BY_HAND)?;
            store
                .db
                .execute(
                    "INSERT INTO message_typed_after(
                         message_id, transcript, transcript_bytes, by_hand)
                     SELECT ?1, transcript, transcript_bytes, 1 FROM message_typed_prompt
                     WHERE from_actor = ?2 AND to_id = ?3 AND body = ?4
                       AND transcript IS NOT NULL",
                    params![id, actor_json(from)?, to, body],
                )
                .map_err(Error::internal)?;
            store.forget_typed_prompt(from, to, body)?;
            Ok(id)
        })
    }

    fn insert_note(
        &self,
        from: &Actor,
        to: &str,
        body: &str,
        status: MessageStatus,
        at: i64,
        binding: Binding,
    ) -> Result<u32, Error> {
        self.insert(
            from,
            to,
            MessageKind::Note,
            body,
            None,
            status,
            None,
            at,
            binding,
            &Payload::Note,
        )
        .map(|message| message.id)
    }
}
