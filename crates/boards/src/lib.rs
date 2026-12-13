mod store;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use store::Store;

use async_trait::async_trait;
use contracts::board::{Board, BoardOp, EditParams, EditResult, PresenceParams, ReadParams};
use contracts::{Actor, EventData, Verb};
use provenance::now_ms;
use rpc::{Bus, Ctx, Module, OpenError, RpcError};
use serde_json::Value;

pub const PRESENCE_TTL_MS: i64 = 30_000;

#[derive(Clone, Debug, PartialEq)]
pub struct PresenceEntry {
    pub actor: Actor,
    pub holding: Vec<String>,
    pub acting: Option<String>,
    seen_at: i64,
}

pub struct Boards {
    store: Mutex<Store>,
    presence: Mutex<HashMap<(String, String), PresenceEntry>>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl Boards {
    pub fn open(dir: &Path, _bus: Bus) -> Result<Self, OpenError> {
        Ok(Self {
            store: Mutex::new(Store::open(dir)?),
            presence: Mutex::default(),
            clock: Box::new(now_ms),
        })
    }

    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    pub fn presence_of(&self, home: &str) -> Vec<PresenceEntry> {
        let now = (self.clock)().max(0);
        let mut map = self
            .presence
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, entry| entry.seen_at + PRESENCE_TTL_MS > now);
        let mut entries: Vec<PresenceEntry> = map
            .iter()
            .filter(|((at_home, _), _)| at_home == home)
            .map(|(_, entry)| entry.clone())
            .collect();
        entries.sort_by(|a, b| a.actor.id.cmp(&b.actor.id));
        entries
    }

    fn store(&self) -> Result<std::sync::MutexGuard<'_, Store>, RpcError> {
        self.store
            .lock()
            .map_err(|_| RpcError::internal("board store poisoned"))
    }

    async fn read(&self, _ctx: &Ctx, p: ReadParams) -> Result<Board, RpcError> {
        let store = self.store()?;
        let shapes = store.shapes(&p.home).map_err(RpcError::internal)?;
        let revision = store.revision(&p.home).map_err(RpcError::internal)?;
        Ok(Board { shapes, revision })
    }

    async fn edit(&self, ctx: &Ctx, p: EditParams) -> Result<EditResult, RpcError> {
        let store = self.store()?;
        let at = (self.clock)().max(0);
        let actor = ctx.actor.clone();
        let home = p.home.clone();
        let (revision, changed) = store.atomically(|_tx| {
            let current = store.revision(&p.home).map_err(RpcError::internal)?;
            if current != p.expected_revision {
                return Err(RpcError::conflict(format!(
                    "the Board is at Revision {current}"
                )));
            }
            let mut changed = 0;
            for op in &p.ops {
                changed += apply(&store, &p.home, &actor, op, at)?;
            }
            if changed > 0 {
                store
                    .set_revision(&p.home, current + 1)
                    .map_err(RpcError::internal)?;
            }
            Ok((current + u64::from(changed > 0), changed))
        })?;
        if changed > 0 {
            ctx.touch(Verb::Wrote, &item(&home))?;
            ctx.emit(EventData::BoardChanged { home });
        }
        Ok(EditResult { revision })
    }

    async fn presence(&self, ctx: &Ctx, p: PresenceParams) -> Result<(), RpcError> {
        let now = (self.clock)().max(0);
        let actor = serde_json::to_string(&ctx.actor).map_err(RpcError::internal)?;
        let mut map = self
            .presence
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, entry| entry.seen_at + PRESENCE_TTL_MS > now);
        map.insert(
            (p.home, actor),
            PresenceEntry {
                actor: ctx.actor.clone(),
                holding: p.holding,
                acting: p.acting,
                seen_at: now,
            },
        );
        Ok(())
    }
}

fn item(home: &str) -> String {
    format!("board:{home}")
}

fn apply(store: &Store, home: &str, actor: &Actor, op: &BoardOp, at: i64) -> Result<u32, RpcError> {
    match op {
        BoardOp::Add { shape } => {
            let mut shape = (**shape).clone();
            shape.owner = actor.clone();
            shape.created_at = at;
            let fresh = store.insert(home, &shape).map_err(RpcError::internal)?;
            if !fresh {
                return Err(RpcError::conflict(format!("shape exists: {}", shape.id)));
            }
            Ok(1)
        }
        BoardOp::Move { id, x, y } => {
            let shape = stored_shape(store, home, id)?;
            refuse_foreign_lock(actor, &shape)?;
            if (shape.x, shape.y) == (*x, *y) {
                return Ok(0);
            }
            store
                .set_position(home, id, *x, *y)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Delete { id } => {
            let shape = stored_shape(store, home, id)?;
            refuse_foreign_lock(actor, &shape)?;
            store
                .delete(home, id)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Lock { id } => {
            let shape = stored_shape(store, home, id)?;
            refuse_foreign_lock(actor, &shape)?;
            store
                .set_lock(home, id, Some(actor), Some(at))
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Unlock { id } => {
            let shape = stored_shape(store, home, id)?;
            refuse_foreign_lock(actor, &shape)?;
            if shape.locked_by.is_none() {
                return Ok(0);
            }
            store
                .set_lock(home, id, None, None)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
    }
}

fn stored_shape(
    store: &Store,
    home: &str,
    id: &str,
) -> Result<contracts::board::BoardShape, RpcError> {
    store
        .shape(home, id)
        .map_err(RpcError::internal)?
        .ok_or_else(|| RpcError::not_found(format!("shape {id}")))
}

fn refuse_foreign_lock(
    actor: &Actor,
    shape: &contracts::board::BoardShape,
) -> Result<(), RpcError> {
    match &shape.locked_by {
        Some(holder) if holder != actor => Err(RpcError::forbidden(format!(
            "shape {} is kept-locked by {}",
            shape.id, holder.id
        ))),
        _ => Ok(()),
    }
}

#[async_trait]
impl Module for Boards {
    fn namespaces(&self) -> &'static [&'static str] {
        &["board"]
    }

    fn revision(&self) -> Option<u64> {
        storage::revision(&self.store().ok()?.db).ok()
    }

    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        contracts::boards_methods!(rpc::dispatch_methods, Boards, self, ctx, method, value)
    }
}
