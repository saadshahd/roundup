//! App-stored Pads in the Project database.

use std::path::Path;

use contracts::Actor;
use contracts::agent::RailVisibility;
use contracts::pad::{Pad, PadNeed, PadNeedKind};
use rpc::OpenError;

use crate::{Error, pick};
use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};
use unicode_normalization::UnicodeNormalization;

/// One creation of a Pad in this Project, read with its exact current text and Revision.
/// Incarnations are scoped to this Project database; callers must retain the Project too.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadSource {
    pub incarnation: i64,
    pub pad: Pad,
}

/// Why a source row was removed. Workstream cleanup is not explicit source revocation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PadDeletion {
    User,
    Cleanup,
    Settled,
    Expired,
}

/// Authoritative lifecycle fact, independent of any later reuse of the Pad's name.
/// Unknown is never permission to substitute a name or grant access.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PadSourceState {
    Live(Box<PadSource>),
    Deleted(PadDeletion),
    Unknown,
}

/// Capture a live source through the existing storage owner. The connection must be to
/// this Project's initialized database. A publication writer uses its own transaction
/// here so the capture and publication commit share one SQLite snapshot.
/// One SELECT reads identity, text and Revision coherently; no file mirror is read.
pub fn source(db: &Connection, name: &str) -> rusqlite::Result<Option<PadSource>> {
    db.query_row(
        "SELECT p.name, p.text, p.updated_at, p.home, p.revision, s.incarnation, p.visibility, p.creator, p.need, p.kept
         FROM pads p JOIN pad_sources s ON s.pad_key = p.key WHERE p.key = ?1",
        [key(name)],
        |row| {
            Ok(PadSource {
                incarnation: row.get(5)?,
                pad: row_to_pad(row)?,
            })
        },
    )
    .optional()
}

/// Look up the recorded incarnation, never a reusable name. Uses the caller's Project
/// transaction, so a publication resolver can read its retained record and this fact
/// without racing source deletion. This supplies facts, not an access grant.
pub fn source_state(db: &Connection, incarnation: i64) -> rusqlite::Result<PadSourceState> {
    db.query_row(
        "SELECT p.name, p.text, p.updated_at, p.home, p.revision, s.incarnation, p.visibility, p.creator, s.deletion, p.need, p.kept
         FROM pad_sources s LEFT JOIN pads p ON p.key = s.pad_key WHERE s.incarnation = ?1",
        [incarnation],
        |row| {
            let deletion: Option<String> = row.get(8)?;
            match deletion.as_deref() {
                None => Ok(PadSourceState::Live(Box::new(PadSource {
                    incarnation: row.get(5)?,
                    pad: row_to_pad(row)?,
                }))),
                Some("user") => Ok(PadSourceState::Deleted(PadDeletion::User)),

                Some("cleanup") => Ok(PadSourceState::Deleted(PadDeletion::Cleanup)),
                Some("settled") => Ok(PadSourceState::Deleted(PadDeletion::Settled)),
                Some("expired") => Ok(PadSourceState::Deleted(PadDeletion::Expired)),
                Some(_) => Err(rusqlite::Error::InvalidQuery),
            }
        },
    )
    .optional()
    .map(|state| state.unwrap_or(PadSourceState::Unknown))
}

const FILES_SETTING: &str = "files";

/// HU12b: `Store::set_text` on the caller's connection, so a coordinator's transaction holds it.
/// P18: a changed text first retains the one it replaces, with its Revision and writer, in the same savepoint.
pub fn set_text_in(
    db: &Connection,
    name: &str,
    text: &str,
    at: i64,
    writer: &Actor,
) -> rusqlite::Result<bool> {
    let writer = serde_json::to_string(writer)
        .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
    db.execute_batch("SAVEPOINT pad_text")?;
    let changed = (|| {
        db.execute(
            "INSERT INTO pad_rounds (incarnation, revision, text, written_by, updated_at)
             SELECT s.incarnation, p.revision, p.text, COALESCE(p.written_by, p.creator), p.updated_at
             FROM pads p JOIN pad_sources s ON s.pad_key = p.key WHERE p.key = ?1 AND p.text <> ?2",
            params![key(name), text],
        )?;
        let updated = db.execute(
            "UPDATE pads SET revision = revision + (text <> ?2),
                 updated_at = CASE WHEN text = ?2 THEN updated_at ELSE ?3 END,
                 written_by = CASE WHEN text = ?2 THEN written_by ELSE ?4 END,
                 text = ?2 WHERE key = ?1",
            params![key(name), text, at, writer],
        )?;
        reconcile_picks(db, name)?;
        Ok(updated)
    })();
    match changed {
        Ok(changed) => {
            db.execute_batch("RELEASE pad_text")?;
            Ok(changed == 1)
        }
        Err(err) => {
            db.execute_batch("ROLLBACK TO pad_text; RELEASE pad_text")?;
            Err(err)
        }
    }
}

fn parse_json<T: serde::de::DeserializeOwned>(value: Option<String>) -> Option<T> {
    value.and_then(|value| serde_json::from_str(&value).ok())
}

fn set_columns(
    db: &Connection,
    name: &str,
    picks: &[pick::Stored],
    stashed: Option<&PadNeed>,
    need: Option<&PadNeed>,
) -> rusqlite::Result<bool> {
    let json = |value: Option<Result<String, serde_json::Error>>| {
        value
            .transpose()
            .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))
    };
    let picks = json((!picks.is_empty()).then(|| serde_json::to_string(picks)))?;
    let stashed = json(stashed.map(serde_json::to_string))?;
    let need = json(need.map(serde_json::to_string))?;
    let changed = db.execute(
        "UPDATE pads SET picks = ?2, pick_need = ?3, need = ?4 WHERE key = ?1",
        params![key(name), picks, stashed, need],
    )?;
    Ok(changed == 1)
}

pub fn reconcile_picks(db: &Connection, name: &str) -> rusqlite::Result<()> {
    let row = db
        .query_row(
            "SELECT text, picks, pick_need, need FROM pads WHERE key = ?1",
            [key(name)],
            |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, Option<String>>(1)?,
                    row.get::<_, Option<String>>(2)?,
                    row.get::<_, Option<String>>(3)?,
                ))
            },
        )
        .optional()?;
    let Some((text, picks, stashed, need)) = row else {
        return Ok(());
    };
    let stored: Vec<pick::Stored> = parse_json(picks).unwrap_or_default();
    let mut stashed: Option<PadNeed> = parse_json(stashed);
    if stored.is_empty() && stashed.is_none() {
        return Ok(());
    }
    let mut need: Option<PadNeed> = parse_json(need);
    let total = pick::blocks(&text).len();
    let kept = pick::keep(stored.clone(), &text);
    if total > 0 && (!kept.is_empty() || stashed.is_some()) {
        let open = total.saturating_sub(kept.len());
        if open == 0 {
            if need.as_ref().is_some_and(|n| n.kind == PadNeedKind::Pick) {
                stashed = need.take();
            }
        } else {
            if need.is_none() {
                need = stashed.take();
            }
            if let Some(need) = need.as_mut().filter(|n| n.kind == PadNeedKind::Pick) {
                need.why = pick::waiting(open);
            }
        }
    }
    set_columns(db, name, &kept, stashed.as_ref(), need.as_ref()).map(|_| ())
}

/// HU12b: whether Pads are stored as files, read on the caller's connection.
pub fn files_on(db: &Connection) -> rusqlite::Result<bool> {
    let value: Option<String> = db
        .query_row(
            "SELECT value FROM pad_settings WHERE key = ?1",
            [FILES_SETTING],
            |row| row.get(0),
        )
        .optional()?;
    Ok(value.as_deref() == Some("true"))
}

pub struct Store {
    pub(crate) db: Connection,
}

impl Store {
    /// `dir` is the Project's data folder; the connection is `storage::connect`'s.
    pub fn open(dir: &Path) -> Result<Self, OpenError> {
        Ok(Self {
            db: storage::connect(dir)?,
        })
    }

    /// Runs `work` in one write transaction: its Store calls commit together or not at all, and no other connection writes meanwhile.
    pub fn atomically<T>(
        &self,
        work: impl FnOnce(&Transaction) -> Result<T, Error>,
    ) -> Result<T, Error> {
        let tx = Transaction::new_unchecked(&self.db, TransactionBehavior::Immediate)
            .map_err(Error::internal)?;
        let out = work(&tx)?;
        tx.commit().map_err(Error::internal)?;
        Ok(out)
    }

    /// False when a Pad with this name already exists.
    pub fn insert(&self, pad: &Pad) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "INSERT OR IGNORE INTO pads (key, name, text, updated_at, home, revision, visibility, position, creator) VALUES (?1, ?2, ?3, ?4, ?5, 1, ?6, (SELECT MAX(position) + 1 FROM pads), ?7)",
            params![
                key(&pad.name),
                pad.name,
                pad.text,
                pad.updated_at,
                pad.home,
                visibility_text(pad.visibility),
                serde_json::to_string(&pad.creator).map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?
            ],
        )?;
        Ok(changed == 1)
    }

    pub fn was_deleted(&self, name: &str) -> rusqlite::Result<bool> {
        self.db.query_row(
            "SELECT EXISTS(SELECT 1 FROM pad_deletions WHERE json_extract(record,'$.pad.name')=?1)",
            [name],
            |r| r.get(0),
        )
    }

    pub fn get(&self, name: &str) -> rusqlite::Result<Option<Pad>> {
        let pad = self
            .db
            .query_row(
                "SELECT p.name, p.text, p.updated_at, p.home, p.revision, s.incarnation, p.visibility, p.creator, p.need, p.kept
                 FROM pads p JOIN pad_sources s ON s.pad_key = p.key WHERE p.key = ?1",
                [key(name)],
                row_to_pad,
            )
            .optional()?;
        pad.map(|pad| {
            let picks = self.picks(&pad.name)?.into_iter().map(Into::into).collect();
            Ok(Pad { picks, ..pad })
        })
        .transpose()
    }

    pub fn picks(&self, name: &str) -> rusqlite::Result<Vec<pick::Stored>> {
        let text: Option<String> = self
            .db
            .query_row(
                "SELECT picks FROM pads WHERE key = ?1",
                [key(name)],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(parse_json(text).unwrap_or_default())
    }

    pub fn pick_need(&self, name: &str) -> rusqlite::Result<Option<PadNeed>> {
        let text: Option<String> = self
            .db
            .query_row(
                "SELECT pick_need FROM pads WHERE key = ?1",
                [key(name)],
                |row| row.get(0),
            )
            .optional()?
            .flatten();
        Ok(parse_json(text))
    }

    pub fn reconcile_picks(&self, name: &str) -> rusqlite::Result<()> {
        reconcile_picks(&self.db, name)
    }

    pub fn set_picks(
        &self,
        name: &str,
        picks: &[pick::Stored],
        stashed: Option<&PadNeed>,
        need: Option<&PadNeed>,
    ) -> rusqlite::Result<bool> {
        set_columns(&self.db, name, picks, stashed, need)
    }

    /// Positioned Pads first in position order, then the rest by name as Finder sorts: ignoring case, digit runs by value.
    pub fn list(&self) -> rusqlite::Result<Vec<Pad>> {
        let mut stmt = self.db.prepare(
            "SELECT p.name, p.text, p.updated_at, p.home, p.revision, s.incarnation, p.visibility, p.creator, p.position, p.need, p.kept, p.key
             FROM pads p JOIN pad_sources s ON s.pad_key = p.key ORDER BY p.position IS NULL, p.position",
        )?;
        let mut rows = stmt
            .query_map([], |row| {
                Ok((
                    row_to_pad(row)?,
                    row.get::<_, Option<i64>>(8)?,
                    row.get::<_, String>(11)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        // The query puts positioned rows first; only the rest has a name order, so a positioned Pad never enters a comparison.
        let positioned = rows.partition_point(|(_, position, _)| position.is_some());
        rows.split_at_mut(positioned)
            .1
            .sort_by(|(_, _, a), (_, _, b)| alphanumeric_sort::compare_str(a, b));
        Ok(rows.into_iter().map(|(pad, _, _)| pad).collect())
    }

    pub fn needing(&self) -> rusqlite::Result<Vec<Pad>> {
        let mut stmt = self.db.prepare(
            "SELECT p.name, p.text, p.updated_at, p.home, p.revision, s.incarnation, p.visibility, p.creator, p.position, p.need, p.kept
             FROM pads p JOIN pad_sources s ON s.pad_key = p.key WHERE p.need IS NOT NULL",
        )?;
        stmt.query_map([], row_to_pad)?.collect()
    }

    /// Caller holds the immediate transaction, so a refetch sees the whole accepted order.
    pub fn set_order(&self, order: &[Pad]) -> rusqlite::Result<()> {
        let mut statement = self
            .db
            .prepare("UPDATE pads SET position = ?2 WHERE key = ?1")?;
        for (position, pad) in order.iter().enumerate() {
            statement.execute(params![key(&pad.name), position as i64])?;
        }
        Ok(())
    }

    /// Caller holds the immediate write transaction and has checked destination occupancy.
    pub fn rename(&self, name: &str, new_name: &str) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE pads SET key = ?2, name = ?3 WHERE key = ?1",
            params![key(name), key(new_name), new_name],
        )?;
        self.db.execute(
            "UPDATE pad_sources SET pad_key = ?2 WHERE pad_key = ?1",
            params![key(name), key(new_name)],
        )?;
        Ok(())
    }

    pub fn set_text(
        &self,
        name: &str,
        text: &str,
        at: i64,
        writer: &Actor,
    ) -> rusqlite::Result<bool> {
        set_text_in(&self.db, name, text, at, writer)
    }

    /// P18: the Pad as it read at `revision`, `None` when no such Revision exists. Loads one row.
    pub fn at_revision(&self, pad: &Pad, revision: u64) -> rusqlite::Result<Option<Pad>> {
        let writer = |text: Option<String>| {
            text.and_then(|text| serde_json::from_str(&text).ok())
                .unwrap_or_else(|| pad.creator.clone())
        };
        if revision == pad.revision {
            let written: Option<String> = self.db.query_row(
                "SELECT written_by FROM pads WHERE key = ?1",
                [key(&pad.name)],
                |row| row.get(0),
            )?;
            return Ok(Some(Pad {
                written_by: Some(writer(written)),
                current: Some(true),
                ..pad.clone()
            }));
        }
        let incarnation: i64 = pad.incarnation.parse().unwrap_or(0);
        self.db
            .query_row(
                "SELECT text, written_by, updated_at FROM pad_rounds WHERE incarnation = ?1 AND revision = ?2",
                params![incarnation, i64::try_from(revision).unwrap_or(i64::MAX)],
                |row| {
                    Ok(Pad {
                        text: row.get(0)?,
                        written_by: Some(writer(row.get(1)?)),
                        updated_at: row.get(2)?,
                        revision,
                        current: Some(false),
                        ..pad.clone()
                    })
                },
            )
            .optional()
    }

    /// Leaves Revision and `updated_at` alone: a visibility is not an edit of the text.
    pub fn set_visibility(&self, name: &str, visibility: RailVisibility) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "UPDATE pads SET visibility = ?2 WHERE key = ?1",
            params![key(name), visibility_text(visibility)],
        )?;
        Ok(changed == 1)
    }

    /// Leaves Revision and `updated_at` alone: a need is not an edit of the text.
    pub fn set_need(&self, name: &str, need: Option<&PadNeed>) -> rusqlite::Result<bool> {
        let text = need
            .map(serde_json::to_string)
            .transpose()
            .map_err(|err| rusqlite::Error::ToSqlConversionFailure(Box::new(err)))?;
        let changed = self.db.execute(
            "UPDATE pads SET need = ?2, pick_need = NULL WHERE key = ?1",
            params![key(name), text],
        )?;
        Ok(changed == 1)
    }

    pub fn set_used(&self, name: &str, at: i64) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE pads SET used_at = ?2 WHERE key = ?1",
            params![key(name), at],
        )?;
        Ok(())
    }

    pub fn expired(&self, before: i64) -> rusqlite::Result<Vec<Pad>> {
        let due: Vec<String> = self
            .db
            .prepare("SELECT name FROM pads WHERE home IS NULL AND kept = 0 AND need IS NULL AND used_at <= ?1 ORDER BY position")?
            .query_map([before], |row| row.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        due.iter()
            .filter_map(|name| self.get(name).transpose())
            .collect()
    }

    pub fn set_kept(&self, name: &str, kept: bool) -> rusqlite::Result<bool> {
        let changed = self.db.execute(
            "UPDATE pads SET kept = ?2 WHERE key = ?1",
            params![key(name), kept],
        )?;
        Ok(changed == 1)
    }

    /// Leaves `updated_at` alone: a Home is not an edit of the text.
    pub fn set_home(&self, name: &str, home: Option<&str>) -> rusqlite::Result<bool> {
        let tx = self.db.unchecked_transaction()?;
        let changed = self.db.execute(
            "UPDATE pads SET home = ?2 WHERE key = ?1",
            params![key(name), home],
        )?;
        if changed == 1 {
            tx.execute(
                "DELETE FROM rail_removal_items WHERE kind='pad-home' AND id=? AND operation IN (SELECT operation FROM rail_deletions WHERE restored=0)",
                [name],
            )?;
        }
        tx.commit()?;
        Ok(changed == 1)
    }

    /// Called only in the same transaction as `delete`, after authorization.
    pub fn record_deletion(&self, name: &str, cause: PadDeletion) -> rusqlite::Result<()> {
        self.db.execute(
            "UPDATE pad_sources SET pad_key = NULL, deletion = ?2 WHERE pad_key = ?1",
            params![
                key(name),
                match cause {
                    PadDeletion::User => "user",
                    PadDeletion::Cleanup => "cleanup",
                    PadDeletion::Settled => "settled",
                    PadDeletion::Expired => "expired",
                }
            ],
        )?;
        Ok(())
    }

    pub fn delete(&self, name: &str) -> rusqlite::Result<bool> {
        let changed = self
            .db
            .execute("DELETE FROM pads WHERE key = ?1", [key(name)])?;
        Ok(changed == 1)
    }

    pub fn files(&self) -> rusqlite::Result<bool> {
        files_on(&self.db)
    }

    pub fn set_files(&self, files: bool) -> rusqlite::Result<()> {
        self.db.execute(
            "INSERT INTO pad_settings (key, value) VALUES (?1, ?2)
             ON CONFLICT(key) DO UPDATE SET value = excluded.value",
            params![FILES_SETTING, files.to_string()],
        )?;
        Ok(())
    }
}

/// Names are unique ignoring case and Unicode normalization: APFS treats both kinds of pair as one file.
/// Case folding NFD text leaves it in NFD, so the result needs no second normalization.
pub(crate) fn key(name: &str) -> String {
    let decomposed: String = name.nfd().collect();
    caseless::default_case_fold_str(&decomposed)
}

fn row_to_pad(row: &rusqlite::Row<'_>) -> rusqlite::Result<Pad> {
    Ok(Pad {
        incarnation: row.get::<_, i64>(5)?.to_string(),
        name: row.get(0)?,
        text: row.get(1)?,
        updated_at: row.get(2)?,
        home: row.get(3)?,
        revision: u64::try_from(row.get::<_, i64>(4)?).unwrap_or(1),
        visibility: match row.get::<_, String>(6)?.as_str() {
            "internal" => RailVisibility::Internal,
            _ => RailVisibility::Shown,
        },
        // LH19: NULL is a Pad from before the creator was kept, the user's.
        creator: row
            .get::<_, Option<String>>(7)?
            .and_then(|text| serde_json::from_str(&text).ok())
            .unwrap_or_else(Actor::user),
        written_by: None,
        current: None,
        need: row
            .get::<_, Option<String>>("need")?
            .and_then(|text| serde_json::from_str(&text).ok()),
        kept: row.get("kept")?,
        picks: Vec::new(),
    })
}

pub(crate) fn visibility_text(visibility: RailVisibility) -> &'static str {
    match visibility {
        RailVisibility::Shown => "shown",
        RailVisibility::Internal => "internal",
    }
}

#[cfg(test)]
mod tests {

    use super::*;

    #[test]
    fn updates_to_a_pad_deleted_through_another_connection_report_no_change() {
        let dir = tempfile::tempdir().unwrap();
        let (one, other) = (
            Store::open(dir.path()).unwrap(),
            Store::open(dir.path()).unwrap(),
        );
        let pad = Pad {
            incarnation: String::new(),
            name: "notes".into(),
            text: String::new(),
            updated_at: 0,
            revision: 1,
            home: None,
            visibility: RailVisibility::Shown,
            creator: Actor::user(),
            written_by: None,
            current: None,
            need: None,
            kept: false,
            picks: Vec::new(),
        };
        one.insert(&pad).unwrap();
        other.delete("notes").unwrap();

        assert!(!one.set_text("notes", "x", 1, &Actor::user()).unwrap());
        assert!(!one.delete("notes").unwrap());
    }
}
