use super::*;
use crate::Error;
use crate::deletion::{client_key, project, retain_as};
use contracts::agent::OperationKey;
use contracts::pad::Pad;
use contracts::pad::{ClearedPad, DeleteParams, KeepParams, SettleClear};
use rusqlite::{OptionalExtension, params};
use storage::ledger::{self, Ledger, Retained};

const EXPIRES_AFTER: i64 = 14 * 86_400_000;

fn names_pad(order: &str, name: &str) -> bool {
    let joins = |c: char| c.is_alphanumeric() || c == '-' || c == '_';
    order.match_indices(name).any(|(at, hit)| {
        !order[..at].chars().next_back().is_some_and(joins)
            && !order[at + hit.len()..].chars().next().is_some_and(joins)
    })
}

pub struct Settled {
    pub project: String,
    pub cleared: Vec<ClearedPad>,
    pub kept: u32,
}

impl Pads {
    pub(super) async fn keep(&self, ctx: &Ctx, p: KeepParams) -> Result<Pad, Error> {
        self.guard_note(ctx, &p.name)?;
        let store = self.store()?;
        let pad = get(&store, &p.name)?;
        if pad.kept == p.kept {
            return Ok(pad);
        }
        found(store.set_kept(&pad.name, p.kept), &pad.name)?;
        if !p.kept {
            store
                .set_used(&pad.name, self.now())
                .map_err(Error::internal)?;
        }
        ctx.emit(EventData::PadChanged(PadName {
            name: pad.name.clone(),
        }));
        Ok(Pad {
            kept: p.kept,
            ..pad
        })
    }

    pub fn settle(
        &self,
        ctx: &Ctx,
        workstream: &str,
        at: i64,
        orders: &[String],
    ) -> Result<Settled, Error> {
        let store = self.store()?;
        let mut files = RemovalFiles::default();
        let settled = store.atomically(|tx| {
            let home: Vec<Pad> = store
                .list()
                .map_err(Error::internal)?
                .into_iter()
                .filter(|pad| pad.home.as_deref() == Some(workstream))
                .collect();
            let project = project(&store.db)?;
            let none = Settled {
                project: project.clone(),
                cleared: Vec::new(),
                kept: 0,
            };
            if home.iter().any(|pad| pad.need.is_some()) {
                return Ok(none);
            }
            let spared =
                |pad: &Pad| pad.kept || orders.iter().any(|order| names_pad(order, &pad.name));
            let kept =
                u32::try_from(home.iter().filter(|pad| spared(pad)).count()).unwrap_or(u32::MAX);
            let record = self.clear_each(
                tx,
                &store,
                &mut files,
                home.iter().filter(|pad| !spared(pad)),
                PadDeletion::Settled,
                &format!("settled-{workstream}-{at}"),
            )?;
            let cleared = record.clone();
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
            Ok(Settled {
                project,
                cleared,
                kept,
            })
        })?;
        files.commit();
        for name in &settled.cleared {
            wrote(ctx, &name.name)?;
        }
        Ok(settled)
    }

    pub fn last_settle(&self, workstream: &str, since: i64) -> Result<Settled, Error> {
        let store = self.store()?;
        let row = store
            .db
            .query_row(
                "SELECT kept, pads FROM pad_settle_clears WHERE workstream=?1 AND at>=?2",
                params![workstream, since],
                |r| Ok((r.get::<_, u32>(0)?, r.get::<_, String>(1)?)),
            )
            .optional()
            .map_err(Error::internal)?;
        let (kept, cleared) = match row {
            Some((kept, pads)) => (
                kept,
                serde_json::from_str::<Vec<ClearedPad>>(&pads).map_err(Error::internal)?,
            ),
            None => (0, Vec::new()),
        };
        Ok(Settled {
            project: project(&store.db)?,
            cleared,
            kept,
        })
    }

    fn clear_each<'a>(
        &self,
        tx: &rusqlite::Transaction,
        store: &Store,
        files: &mut RemovalFiles,
        pads: impl Iterator<Item = &'a Pad>,
        cause: PadDeletion,
        prefix: &str,
    ) -> Result<Vec<ClearedPad>, Error> {
        let user = Actor::user();
        let actor = serde_json::to_string(&user).map_err(Error::internal)?;
        let mut record = Vec::new();
        for pad in pads {
            let operation = format!("{prefix}-{}", record.len());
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
                Err(_) => return Err(Error::internal("clear operation already used")),
            }
            retain_as(tx, &user, &p, &key)?;
            store
                .record_deletion(&pad.name, cause)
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
        }
        Ok(record)
    }

    pub fn expire(&self, ctx: &Ctx) -> Result<Vec<String>, Error> {
        let at = self.now();
        let store = self.store()?;
        let mut files = RemovalFiles::default();
        let cleared = store.atomically(|tx| {
            let due = store.expired(at - EXPIRES_AFTER).map_err(Error::internal)?;
            let record = self.clear_each(
                tx,
                &store,
                &mut files,
                due.iter(),
                PadDeletion::Expired,
                &format!("expired-{at}"),
            )?;
            if !record.is_empty() {
                tx.execute(
                    "INSERT INTO pad_settle_clears(workstream, at, kept, pads) VALUES('',?1,0,?2)
                     ON CONFLICT(workstream) DO UPDATE SET at=?1, kept=0, pads=?2",
                    params![at, serde_json::to_string(&record).map_err(Error::internal)?],
                )
                .map_err(Error::internal)?;
            }
            Ok(record.into_iter().map(|pad| pad.name).collect::<Vec<_>>())
        })?;
        files.commit();
        for name in &cleared {
            wrote(ctx, name)?;
        }
        Ok(cleared)
    }

    pub fn start_expiry(self: &std::sync::Arc<Self>, ctx: Ctx, every: std::time::Duration) {
        let pads = std::sync::Arc::downgrade(self);
        tokio::spawn(async move {
            let mut ticks = tokio::time::interval(every);
            ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            loop {
                ticks.tick().await;
                let Some(pads) = pads.upgrade() else { break };
                if let Err(err) = pads.expire(&ctx) {
                    log::warn!("old Pads not cleared: {err}");
                }
            }
        });
    }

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
                workstream: Some(workstream).filter(|name| !name.is_empty()),
                at,
                kept,
                project: project.clone(),
                pads,
            });
        }
        Ok(out)
    }
}
