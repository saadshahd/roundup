mod library;
mod store;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use store::Store;

use async_trait::async_trait;
use contracts::board::{
    Board, BoardOp, EditParams, EditResult, Library, LibraryItems, LibraryParams, PresenceParams,
    ReadParams,
};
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
    dir: PathBuf,
    presence: Mutex<HashMap<(String, String), PresenceEntry>>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl Boards {
    pub fn open(dir: &Path, _bus: Bus) -> Result<Self, OpenError> {
        Ok(Self {
            store: Mutex::new(Store::open(dir)?),
            dir: dir.to_owned(),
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
        let items = store.items(&p.home).map_err(RpcError::internal)?;
        let revision = store.revision(&p.home).map_err(RpcError::internal)?;
        Ok(Board { items, revision })
    }

    async fn library(&self, _ctx: &Ctx, _p: LibraryParams) -> Result<Library, RpcError> {
        let items = library::load(&self.dir)?;
        Ok(Library {
            items: library::entries(&items),
        })
    }

    async fn library_read(&self, _ctx: &Ctx) -> Result<LibraryItems, RpcError> {
        Ok(LibraryItems {
            library_items: library::load(&self.dir)?,
        })
    }

    async fn library_save(&self, _ctx: &Ctx, p: LibraryItems) -> Result<(), RpcError> {
        library::save(&self.dir, &p.library_items)
    }

    async fn edit(&self, ctx: &Ctx, p: EditParams) -> Result<EditResult, RpcError> {
        let store = self.store()?;
        let at = (self.clock)().max(0);
        let actor = ctx.actor.clone();
        let home = p.home.clone();
        let shapes = if p.ops.iter().any(|op| matches!(op, BoardOp::Place { .. })) {
            library::load(&self.dir)?
        } else {
            Vec::new()
        };
        let (revision, changed) = store.atomically(|_tx| {
            let current = store.revision(&p.home).map_err(RpcError::internal)?;
            if current != p.expected_revision {
                return Err(RpcError::conflict(format!(
                    "the Board is at Revision {current}"
                )));
            }
            let mut changed = 0;
            for op in &p.ops {
                changed += apply(&store, &p.home, &actor, op, at, &shapes)?;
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

fn apply(
    store: &Store,
    home: &str,
    actor: &Actor,
    op: &BoardOp,
    at: i64,
    shapes: &[Value],
) -> Result<u32, RpcError> {
    match op {
        BoardOp::Add { item } => {
            let mut item = (**item).clone();
            item.owner = actor.clone();
            item.created_at = at;
            let fresh = store.insert(home, &item).map_err(RpcError::internal)?;
            if !fresh {
                return Err(RpcError::conflict(format!("item exists: {}", item.id)));
            }
            Ok(1)
        }
        BoardOp::Place { item, x, y } => {
            let shape = library::find(shapes, item)?;
            let mut count = 0;
            for mut placed in library::placed(store, home, shape, (*x, *y), at)? {
                placed.owner = actor.clone();
                store.insert(home, &placed).map_err(RpcError::internal)?;
                count += 1;
            }
            Ok(count)
        }
        BoardOp::Update { id, element } => {
            let item = stored_item(store, home, id)?;
            refuse_foreign_lock(actor, &item)?;
            if item.element == *element {
                return Ok(0);
            }
            store
                .set_element(home, id, element)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Delete { id } => {
            let item = stored_item(store, home, id)?;
            refuse_foreign_lock(actor, &item)?;
            store
                .delete(home, id)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Lock { id } => {
            let item = stored_item(store, home, id)?;
            refuse_foreign_lock(actor, &item)?;
            store
                .set_lock(home, id, Some(actor), Some(at))
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Unlock { id } => {
            let item = stored_item(store, home, id)?;
            refuse_foreign_lock(actor, &item)?;
            if item.locked_by.is_none() {
                return Ok(0);
            }
            store
                .set_lock(home, id, None, None)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
    }
}

fn stored_item(
    store: &Store,
    home: &str,
    id: &str,
) -> Result<contracts::board::BoardItem, RpcError> {
    store
        .item(home, id)
        .map_err(RpcError::internal)?
        .ok_or_else(|| RpcError::not_found(format!("item {id}")))
}

fn refuse_foreign_lock(actor: &Actor, item: &contracts::board::BoardItem) -> Result<(), RpcError> {
    match &item.locked_by {
        Some(holder) if holder != actor => Err(RpcError::forbidden(format!(
            "item {} is kept-locked by {}",
            item.id, holder.id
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
