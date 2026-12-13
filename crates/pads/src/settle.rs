//! PA10, PA11: a settled Workstream's Pads leave in one transaction, each through the retained deletion.
use super::*;
use crate::deletion::{client_key, project, retain_as};
use contracts::pad::Pad;
use crate::Error;
use contracts::agent::OperationKey;
use contracts::pad::{ClearedPad, DeleteParams, KeepParams, SettleClear};
use rusqlite::params;
use storage::ledger::{self, Ledger, Retained};

/// What one settle clear removed and left.
pub struct Settled {
    pub cleared: Vec<String>,
    pub kept: u32,
}

impl Pads {
    /// PA9: any Actor keeps or unkeeps. Revision and `updated_at` stay; no Touch is logged.
    pub(super) async fn keep(&self, ctx: &Ctx, p: KeepParams) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        if pad.kept == p.kept {
            return Ok(pad);
        }
        found(store.set_kept(&pad.name, p.kept), &pad.name)?;
        ctx.emit(EventData::PadChanged(PadName {
            name: pad.name.clone(),
        }));
        Ok(Pad {
            kept: p.kept,
            ..pad
        })
    }

    /// PA10: when no Pad of `workstream` holds an open need, every unkept Pad of it leaves as the
    /// user's own retained deletion with cause `Settled`, and the clear is recorded for PA11.
    pub fn settle(&self, ctx: &Ctx, workstream: &str, at: i64) -> Result<Settled, Error> {
        let store = self.store()?;
        let mut files = RemovalFiles::default();
        let settled = store.atomically(|tx| {
            let home: Vec<Pad> = store
                .list()
                .map_err(Error::internal)?
                .into_iter()
                .filter(|pad| pad.home.as_deref() == Some(workstream))
                .collect();
            let none = Settled {
                cleared: Vec::new(),
                kept: 0,
            };
            if home.iter().any(|pad| pad.need.is_some()) {
                return Ok(none);
            }
            let kept = u32::try_from(home.iter().filter(|pad| pad.kept).count()).unwrap_or(u32::MAX);
            let user = Actor::user();
            let actor = serde_json::to_string(&user).map_err(Error::internal)?;
            let mut cleared = Vec::new();
            let mut record = Vec::new();
            for pad in home.iter().filter(|pad| !pad.kept) {
                let operation = format!("settled-{workstream}-{at}-{}", cleared.len());
                let p = DeleteParams {
                    name: pad.name.clone(),
                    operation: OperationKey::new(operation.as_str()).map_err(Error::internal)?,
                    expected_incarnation: Some(pad.incarnation.clone()),
                };
                let key = client_key(&operation);
                let request = serde_json::to_string(&p).map_err(Error::internal)?;
                match ledger::retain(tx, Ledger::Pads, &actor, &key, &request) {
                    Ok(Retained::Fresh) => {}
                    Ok(Retained::Replay(_)) => continue,
                    Err(_) => return Err(Error::internal("settle operation already used")),
                }
                retain_as(tx, &user, &p, &key)?;
                store
                    .record_deletion(&pad.name, PadDeletion::Settled)
                    .map_err(Error::internal)?;
                found(store.delete(&pad.name), &pad.name)?;
                if store.files().map_err(Error::internal)? {
                    files.stage(&self.files_dir, &pad.name)?;
                }
                record.push(ClearedPad {
                    name: pad.name.clone(),
                    operation,
                    restored: false,
                });
                cleared.push(pad.name.clone());
            }
            if !cleared.is_empty() {
                tx.execute(
                    "INSERT INTO pad_settle_clears(workstream, at, kept, pads) VALUES(?1,?2,?3,?4)
                     ON CONFLICT(workstream) DO UPDATE SET at=?2, kept=?3, pads=?4",
                    params![
                        workstream,
                        at,
                        kept,
                        serde_json::to_string(&record).map_err(Error::internal)?
                    ],
                )
                .map_err(Error::internal)?;
            }
            Ok(Settled { cleared, kept })
        })?;
        files.commit();
        for name in &settled.cleared {
            wrote(ctx, name)?;
        }
        Ok(settled)
    }

    /// PA11: the latest settle clear of each Workstream, each Pad with whether its deletion was restored.
    pub(super) async fn cleared(&self, _: &Ctx, _: ()) -> Result<Vec<SettleClear>, Error> {
        let store = self.store()?;
        let mut stmt = store
            .db
            .prepare("SELECT workstream, at, kept, pads FROM pad_settle_clears ORDER BY at DESC")
            .map_err(Error::internal)?;
        let rows = stmt
            .query_map([], |r| {
                Ok((
                    r.get::<_, String>(0)?,
                    r.get::<_, i64>(1)?,
                    r.get::<_, u32>(2)?,
                    r.get::<_, String>(3)?,
                ))
            })
            .map_err(Error::internal)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(Error::internal)?;
        let project = project(&store.db)?;
        let mut out = Vec::new();
        for (workstream, at, kept, pads) in rows {
            let mut pads: Vec<ClearedPad> = serde_json::from_str(&pads).map_err(Error::internal)?;
            for pad in &mut pads {
                pad.restored = store
                    .db
                    .query_row(
                        "SELECT restored FROM pad_deletions WHERE operation=?1",
                        [client_key(&pad.operation)],
                        |r| r.get(0),
                    )
                    .unwrap_or(true);
            }
            out.push(SettleClear {
                workstream,
                at,
                kept,
                project: project.clone(),
                pads,
            });
        }
        Ok(out)
    }
}
