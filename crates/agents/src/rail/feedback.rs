use super::*;
use contracts::feedback::{Call, Draft, Note};

#[derive(Clone)]
pub(crate) struct Kept {
    pub draft: Draft,
    pub keys: Vec<(String, String)>,
}

fn number(id: &str) -> Result<i64, StoreError> {
    id.parse()
        .map_err(|_| StoreError::not_found(format!("feedback draft {id}")))
}

fn unsigned(time: i64) -> Result<u64, StoreError> {
    Ok(u64::try_from(time)?)
}

fn read(db: &Connection, id: i64) -> Result<Option<Draft>, StoreError> {
    let head: Option<(String, String, Option<i64>)> = db
        .query_row(
            "SELECT tool, text, issue FROM feedback_drafts WHERE id = ?",
            params![id],
            |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)),
        )
        .optional()?;
    let Some((tool, text, issue)) = head else {
        return Ok(None);
    };
    let mut calls = Vec::new();
    let mut stmt = db.prepare(
        "SELECT time, agent, error, input, engine, model FROM feedback_calls WHERE draft = ? ORDER BY time, id",
    )?;
    for row in stmt.query_map(params![id], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
            row.get(5)?,
        ))
    })? {
        let (time, agent, error, input, engine, model): (
            i64,
            String,
            String,
            String,
            Option<String>,
            Option<String>,
        ) = row?;
        calls.push(Call {
            time: unsigned(time)?,
            agent,
            error,
            input,
            engine,
            model,
        });
    }
    let mut notes = Vec::new();
    let mut stmt = db.prepare(
        "SELECT time, agent, text, engine, model FROM feedback_notes WHERE draft = ? ORDER BY time, id",
    )?;
    for row in stmt.query_map(params![id], |row| {
        Ok((
            row.get(0)?,
            row.get(1)?,
            row.get(2)?,
            row.get(3)?,
            row.get(4)?,
        ))
    })? {
        let (time, agent, text, engine, model): (
            i64,
            String,
            String,
            Option<String>,
            Option<String>,
        ) = row?;
        notes.push(Note {
            time: unsigned(time)?,
            agent,
            text,
            engine,
            model,
        });
    }
    Ok(Some(Draft {
        id: id.to_string(),
        text,
        issue: issue.map(u64::try_from).transpose()?,
        tool,
        calls,
        notes,
    }))
}

fn ids_of(db: &Connection, agent: Option<&str>) -> Result<Vec<i64>, StoreError> {
    let mut stmt = match agent {
        Some(_) => db.prepare(
            "SELECT draft FROM feedback_calls WHERE agent = ?1 UNION SELECT draft FROM feedback_notes WHERE agent = ?1 ORDER BY 1 DESC",
        )?,
        None => db.prepare("SELECT id FROM feedback_drafts WHERE ?1 IS NULL ORDER BY id DESC")?,
    };
    let rows = stmt.query_map(params![agent], |row| row.get(0))?;
    Ok(rows.collect::<Result<_, _>>()?)
}

fn delete(db: &Connection, id: i64) -> Result<(), StoreError> {
    for table in ["feedback_keys", "feedback_calls", "feedback_notes"] {
        db.execute(&format!("DELETE FROM {table} WHERE draft = ?"), params![id])?;
    }
    db.execute("DELETE FROM feedback_drafts WHERE id = ?", params![id])?;
    Ok(())
}

fn add_call(db: &Connection, draft: i64, call: &Call) -> Result<(), StoreError> {
    db.execute(
        "INSERT INTO feedback_calls (draft, time, agent, error, input, engine, model) VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![
            draft,
            i64::try_from(call.time)?,
            call.agent,
            call.error,
            call.input,
            call.engine,
            call.model
        ],
    )?;
    Ok(())
}

fn add_note(db: &Connection, draft: i64, note: &Note) -> Result<(), StoreError> {
    db.execute(
        "INSERT INTO feedback_notes (draft, time, agent, text, engine, model) VALUES (?, ?, ?, ?, ?, ?)",
        params![
            draft,
            i64::try_from(note.time)?,
            note.agent,
            note.text,
            note.engine,
            note.model
        ],
    )?;
    Ok(())
}

impl Rail {
    pub(crate) fn feedback_counts(
        &self,
    ) -> Result<std::collections::HashMap<String, u32>, StoreError> {
        let mut statement = self.db.prepare_cached(
            "SELECT agent, COUNT(*) FROM (SELECT agent, draft FROM feedback_calls UNION SELECT agent, draft FROM feedback_notes) GROUP BY agent",
        )?;
        let rows = statement.query_map([], |row| {
            Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?))
        })?;
        let mut counts = std::collections::HashMap::new();
        for row in rows {
            let (agent, count) = row?;
            counts.insert(agent, u32::try_from(count)?);
        }
        Ok(counts)
    }

    pub(crate) fn feedback_ids_of(&self, agent: &str) -> Result<Vec<String>, StoreError> {
        Ok(ids_of(&self.db, Some(agent))?
            .into_iter()
            .map(|id| id.to_string())
            .collect())
    }

    pub(crate) fn feedback_draft(&self, id: &str) -> Result<Option<Draft>, StoreError> {
        read(&self.db, number(id)?)
    }

    pub(crate) fn feedback_drafts(&self, agent: Option<&str>) -> Result<Vec<Draft>, StoreError> {
        let mut drafts = Vec::new();
        for id in ids_of(&self.db, agent)? {
            drafts.extend(read(&self.db, id)?);
        }
        Ok(drafts)
    }

    pub(crate) fn feedback_record_now(
        &mut self,
        key: &str,
        tool: &str,
        call: &Call,
        text: &str,
    ) -> Result<bool, StoreError> {
        let waits = self.db.busy_timeout(std::time::Duration::ZERO);
        let recorded = waits
            .map_err(StoreError::from)
            .and_then(|()| self.feedback_record(key, tool, call, text));
        self.db.busy_timeout(std::time::Duration::from_secs(5))?;
        match recorded {
            Ok(_) => Ok(true),
            Err(StoreError::Sql(err))
                if err.sqlite_error_code() == Some(rusqlite::ErrorCode::DatabaseBusy) =>
            {
                Ok(false)
            }
            Err(err) => Err(err),
        }
    }

    pub(crate) fn feedback_record(
        &mut self,
        key: &str,
        tool: &str,
        call: &Call,
        text: &str,
    ) -> Result<String, StoreError> {
        let tx = self.db.transaction()?;
        let known: Option<i64> = tx
            .query_row(
                "SELECT draft FROM feedback_keys WHERE key = ?",
                params![key],
                |row| row.get(0),
            )
            .optional()?;
        let draft = match known {
            Some(draft) => draft,
            None => {
                tx.execute(
                    "INSERT INTO feedback_drafts (tool, text) VALUES (?, ?)",
                    params![tool, text],
                )?;
                let draft = tx.last_insert_rowid();
                tx.execute(
                    "INSERT INTO feedback_keys (key, tool, draft) VALUES (?, ?, ?)",
                    params![key, tool, draft],
                )?;
                draft
            }
        };
        add_call(&tx, draft, call)?;
        tx.commit()?;
        Ok(draft.to_string())
    }

    pub(crate) fn feedback_note(
        &mut self,
        tool: Option<&str>,
        issue: Option<u64>,
        note: &Note,
    ) -> Result<String, StoreError> {
        let tx = self.db.transaction()?;
        let matched: Option<i64> = match tool {
            Some(tool) => tx
                .query_row(
                    "SELECT id FROM feedback_drafts WHERE tool = ?1 OR id IN (SELECT draft FROM feedback_keys WHERE tool = ?1) ORDER BY id DESC LIMIT 1",
                    params![tool],
                    |row| row.get(0),
                )
                .optional()?,
            None => None,
        };
        let issue = issue.map(i64::try_from).transpose()?;
        let draft = match matched {
            Some(draft) => {
                if issue.is_some() {
                    tx.execute(
                        "UPDATE feedback_drafts SET issue = ? WHERE id = ?",
                        params![issue, draft],
                    )?;
                }
                draft
            }
            None => {
                tx.execute(
                    "INSERT INTO feedback_drafts (tool, text, issue) VALUES (?, ?, ?)",
                    params![tool.unwrap_or_default(), note.text, issue],
                )?;
                tx.last_insert_rowid()
            }
        };
        add_note(&tx, draft, note)?;
        tx.commit()?;
        Ok(draft.to_string())
    }

    pub(crate) fn feedback_remove(&mut self, id: &str) -> Result<Option<Kept>, StoreError> {
        let id = number(id)?;
        let tx = self.db.transaction()?;
        let Some(draft) = read(&tx, id)? else {
            return Ok(None);
        };
        let keys = {
            let mut stmt = tx.prepare("SELECT key, tool FROM feedback_keys WHERE draft = ?")?;
            let rows = stmt.query_map(params![id], |row| Ok((row.get(0)?, row.get(1)?)))?;
            rows.collect::<Result<Vec<_>, _>>()?
        };
        delete(&tx, id)?;
        tx.commit()?;
        Ok(Some(Kept { draft, keys }))
    }

    pub(crate) fn feedback_restore(&mut self, kept: &Kept) -> Result<(), StoreError> {
        let draft = &kept.draft;
        let id = number(&draft.id)?;
        let tx = self.db.transaction()?;
        tx.execute(
            "INSERT INTO feedback_drafts (id, tool, text, issue) VALUES (?, ?, ?, ?)",
            params![
                id,
                draft.tool,
                draft.text,
                draft.issue.map(i64::try_from).transpose()?
            ],
        )?;
        for (key, tool) in &kept.keys {
            tx.execute(
                "INSERT OR IGNORE INTO feedback_keys (key, tool, draft) VALUES (?, ?, ?)",
                params![key, tool, id],
            )?;
        }
        for call in &draft.calls {
            add_call(&tx, id, call)?;
        }
        for note in &draft.notes {
            add_note(&tx, id, note)?;
        }
        tx.commit()?;
        Ok(())
    }

    pub(crate) fn feedback_merge(&mut self, ids: &[String]) -> Result<Draft, StoreError> {
        let mut chosen: Vec<i64> = Vec::new();
        for id in ids {
            let id = number(id)?;
            if !chosen.contains(&id) {
                chosen.push(id);
            }
        }
        if chosen.len() < 2 {
            return Err(StoreError::invalid("a merge needs two or more drafts"));
        }
        let tx = self.db.transaction()?;
        let mut drafts = Vec::new();
        for id in &chosen {
            drafts.push(
                read(&tx, *id)?
                    .ok_or_else(|| StoreError::not_found(format!("feedback draft {id}")))?,
            );
        }
        let text = drafts
            .iter()
            .map(|draft| draft.text.as_str())
            .collect::<Vec<_>>()
            .join("\n\n");
        let first = drafts
            .first()
            .ok_or_else(|| StoreError::invalid("no drafts"))?;
        let issue = drafts
            .iter()
            .find_map(|draft| draft.issue)
            .map(i64::try_from)
            .transpose()?;
        tx.execute(
            "INSERT INTO feedback_drafts (tool, text, issue) VALUES (?, ?, ?)",
            params![first.tool, text, issue],
        )?;
        let merged = tx.last_insert_rowid();
        for id in &chosen {
            for table in ["feedback_keys", "feedback_calls", "feedback_notes"] {
                tx.execute(
                    &format!("UPDATE {table} SET draft = ? WHERE draft = ?"),
                    params![merged, id],
                )?;
            }
            tx.execute("DELETE FROM feedback_drafts WHERE id = ?", params![id])?;
        }
        let draft =
            read(&tx, merged)?.ok_or_else(|| StoreError::internal("the merged draft vanished"))?;
        tx.commit()?;
        Ok(draft)
    }

    pub(crate) fn feedback_forget_agent(&mut self, agent: &str) -> Result<(), StoreError> {
        let tx = self.db.transaction()?;
        let solo: Vec<i64> = {
            let mut stmt = tx.prepare(
                "SELECT draft FROM feedback_calls WHERE agent = ?1 UNION SELECT draft FROM feedback_notes WHERE agent = ?1",
            )?;
            let rows = stmt.query_map(params![agent], |row| row.get::<_, i64>(0))?;
            rows.collect::<Result<_, _>>()?
        };
        for draft in solo {
            let others: i64 = tx.query_row(
                "SELECT (SELECT COUNT(*) FROM feedback_calls WHERE draft = ?1 AND agent <> ?2) + (SELECT COUNT(*) FROM feedback_notes WHERE draft = ?1 AND agent <> ?2)",
                params![draft, agent],
                |row| row.get(0),
            )?;
            if others == 0 {
                delete(&tx, draft)?;
            }
        }
        tx.commit()?;
        Ok(())
    }
}
