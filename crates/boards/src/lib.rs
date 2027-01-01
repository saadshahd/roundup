mod library;
mod store;
use library::Library;
use std::collections::HashMap;
use std::path::Path;
use std::sync::Mutex;
use store::Store;

use async_trait::async_trait;
use contracts::board::{
    Board, BoardItem, BoardOp, BoardReadParams, EditParams, EditResult, ItemRef, LibraryItems,
    LibraryParams, Presence, PresenceParams, PresentActor, ReadParams,
};
use contracts::{Actor, ActorKind, EventData, Verb};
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
    library: Library,
    presence: Mutex<HashMap<(String, String), PresenceEntry>>,
    clock: Box<dyn Fn() -> i64 + Send + Sync>,
}

impl Boards {
    pub fn open(dir: &Path, _bus: Bus) -> Result<Self, OpenError> {
        Ok(Self {
            store: Mutex::new(Store::open(dir)?),
            library: Library::at(library::library_path(dir)),
            presence: Mutex::default(),
            clock: Box::new(now_ms),
        })
    }

    pub fn with_clock(mut self, clock: impl Fn() -> i64 + Send + Sync + 'static) -> Self {
        self.clock = Box::new(clock);
        self
    }

    pub fn presence_of(&self, home: &str) -> Vec<PresenceEntry> {
        self.presence_at(home, (self.clock)().max(0))
    }

    fn presence_at(&self, home: &str, now: i64) -> Vec<PresenceEntry> {
        let mut map = self
            .presence
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, entry| entry.seen_at.saturating_add(PRESENCE_TTL_MS) > now);
        let mut entries: Vec<PresenceEntry> = map
            .iter()
            .filter(|((at_home, _), _)| at_home == home)
            .map(|(_, entry)| entry.clone())
            .collect();
        entries.sort_by(|a, b| a.actor.id.cmp(&b.actor.id));
        entries
    }

    fn record_presence(
        &self,
        home: String,
        actor: Actor,
        holding: Vec<String>,
        acting: Option<String>,
        now: i64,
    ) -> Result<(), RpcError> {
        let key = serde_json::to_string(&actor).map_err(RpcError::internal)?;
        let mut map = self
            .presence
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        map.retain(|_, entry| entry.seen_at.saturating_add(PRESENCE_TTL_MS) > now);
        map.insert(
            (home, key),
            PresenceEntry {
                actor,
                holding,
                acting,
                seen_at: now,
            },
        );
        Ok(())
    }

    fn store(&self) -> Result<std::sync::MutexGuard<'_, Store>, RpcError> {
        self.store
            .lock()
            .map_err(|_| RpcError::internal("board store poisoned"))
    }

    async fn read(&self, _ctx: &Ctx, p: BoardReadParams) -> Result<Board, RpcError> {
        let home = p.home.ok_or_else(|| {
            RpcError::new(
                rpc::code::INVALID_PARAMS,
                "`home` names the Workstream whose Board to read; only an Agent under a Workstream may leave it out",
            )
        })?;
        let store = self.store()?;
        let items = store.items(&home).map_err(RpcError::internal)?;
        let revision = store.revision(&home).map_err(RpcError::internal)?;
        Ok(Board { items, revision })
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
                changed += apply(&store, &self.library, &p.home, &actor, op, at)?;
            }
            if changed > 0 {
                store
                    .set_revision(&p.home, current + 1)
                    .map_err(RpcError::internal)?;
            }
            Ok((current + u64::from(changed > 0), changed))
        })?;
        drop(store);
        if changed > 0 {
            ctx.touch(Verb::Wrote, &item(&home))?;
            ctx.emit(EventData::BoardChanged { home: home.clone() });
        }
        if actor.kind == ActorKind::Agent {
            self.record_presence(home, actor, Vec::new(), None, at)?;
        }
        Ok(EditResult { revision })
    }

    async fn library(
        &self,
        _ctx: &Ctx,
        _p: LibraryParams,
    ) -> Result<contracts::board::Library, RpcError> {
        let items = self.library.items()?;
        Ok(contracts::board::Library {
            items: items.iter().map(library::summary).collect(),
        })
    }

    async fn read_library(&self, _ctx: &Ctx) -> Result<LibraryItems, RpcError> {
        Ok(LibraryItems {
            library_items: self.library.items()?,
        })
    }

    async fn save_library(&self, _ctx: &Ctx, p: LibraryItems) -> Result<(), RpcError> {
        self.library.save(p.library_items)
    }

    async fn presence(&self, ctx: &Ctx, p: PresenceParams) -> Result<(), RpcError> {
        let now = (self.clock)().max(0);
        self.record_presence(p.home, ctx.actor.clone(), p.holding, p.acting, now)
    }

    async fn read_presence(&self, _ctx: &Ctx, p: ReadParams) -> Result<Presence, RpcError> {
        let now = (self.clock)().max(0);
        let actors = self
            .presence_at(&p.home, now)
            .into_iter()
            .map(|entry| PresentActor {
                actor: entry.actor,
                holding: entry.holding,
                acting: entry.acting,
                age_ms: u64::try_from(now.saturating_sub(entry.seen_at)).unwrap_or(0),
            })
            .collect();
        Ok(Presence { actors })
    }
}

fn item(home: &str) -> String {
    format!("board:{home}")
}

fn apply(
    store: &Store,
    library: &Library,
    home: &str,
    actor: &Actor,
    op: &BoardOp,
    at: i64,
) -> Result<u32, RpcError> {
    match op {
        BoardOp::Add { item } => add(store, home, actor, (**item).clone(), at),
        BoardOp::Place { item, x, y } => {
            let items = library.items()?;
            let mut changed = 0;
            for element in library::placed(library::find(&items, item)?, *x, *y)? {
                let id = element
                    .get("id")
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
                    .try_into()
                    .map_err(RpcError::internal)?;
                let item = BoardItem {
                    id,
                    owner: actor.clone(),
                    element,
                    created_at: at,
                    locked_by: None,
                    locked_at: None,
                };
                changed += add(store, home, actor, item, at)?;
            }
            Ok(changed)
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
        BoardOp::Delete { id, item } => {
            let id = target(id.as_deref(), item.as_ref())?;
            let item = stored_item(store, home, id)?;
            refuse_foreign_lock(actor, &item)?;
            store
                .delete(home, id)
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Lock { id, item } => {
            let id = target(id.as_deref(), item.as_ref())?;
            let item = stored_item(store, home, id)?;
            refuse_foreign_lock(actor, &item)?;
            store
                .set_lock(home, id, Some(actor), Some(at))
                .map_err(RpcError::internal)
                .map(u32::from)
        }
        BoardOp::Unlock { id, item } => {
            let id = target(id.as_deref(), item.as_ref())?;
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

fn target<'a>(id: Option<&'a str>, item: Option<&'a ItemRef>) -> Result<&'a str, RpcError> {
    match (id, item) {
        (Some(id), None) => Ok(id),
        (None, Some(item)) => Ok(&item.id),
        (Some(id), Some(item)) if id == item.id => Ok(id),
        _ => Err(RpcError::new(
            rpc::code::INVALID_PARAMS,
            "invalid params: the op names no single item by `id` or `item.id`",
        )),
    }
}

fn add(
    store: &Store,
    home: &str,
    actor: &Actor,
    mut item: BoardItem,
    at: i64,
) -> Result<u32, RpcError> {
    item.owner = actor.clone();
    item.created_at = at;
    let fresh = store.insert(home, &item).map_err(RpcError::internal)?;
    if !fresh {
        return Err(RpcError::conflict(format!("item exists: {}", item.id)));
    }
    Ok(1)
}

fn stored_item(store: &Store, home: &str, id: &str) -> Result<BoardItem, RpcError> {
    store
        .item(home, id)
        .map_err(RpcError::internal)?
        .ok_or_else(|| RpcError::not_found(format!("item {id}")))
}

fn refuse_foreign_lock(actor: &Actor, item: &BoardItem) -> Result<(), RpcError> {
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
        if method == "board.edit" {
            check_ops(&value)?;
        }
        contracts::boards_methods!(rpc::dispatch_methods, Boards, self, ctx, method, value)
    }
}

const OP_FIELDS: &[(&str, &[&str])] = &[
    ("add", &["item"]),
    ("update", &["id", "element"]),
    ("delete", &[]),
    ("lock", &[]),
    ("unlock", &[]),
    ("place", &["item", "x", "y"]),
];

const ID_OPS: &[&str] = &["delete", "lock", "unlock"];

fn check_ops(value: &Value) -> Result<(), RpcError> {
    let Some(ops) = value.get("ops").and_then(Value::as_array) else {
        return Ok(());
    };
    for (at, op) in ops.iter().enumerate() {
        let Some(fields) = op.as_object() else {
            continue;
        };
        let kind = fields.get("op").and_then(Value::as_str).unwrap_or_default();
        let Some((_, wants)) = OP_FIELDS.iter().find(|(name, _)| *name == kind) else {
            let kinds: Vec<&str> = OP_FIELDS.iter().map(|(name, _)| *name).collect();
            return Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                format!(
                    "invalid params: ops[{at}] has no known `op`; it is one of {}",
                    kinds.join(", ")
                ),
            ));
        };
        if ID_OPS.contains(&kind) {
            let top = fields.get("id").and_then(Value::as_str);
            let inner = fields
                .get("item")
                .and_then(|item| item.get("id"))
                .and_then(Value::as_str);
            if top.is_none() && inner.is_none() || top.is_some() && inner.is_some() && top != inner
            {
                return Err(RpcError::new(
                    rpc::code::INVALID_PARAMS,
                    format!(
                        "invalid params: ops[{at}] ({kind}) needs one item id: `id` at its top level, as {{\"op\":\"{kind}\",\"id\":\"w1\"}}, or `item.id` holding the same id"
                    ),
                ));
            }
            continue;
        }
        let missing: Vec<&str> = wants
            .iter()
            .copied()
            .filter(|field| !fields.contains_key(*field))
            .collect();
        if missing.is_empty() {
            continue;
        }
        let unknown: Vec<&str> = fields
            .keys()
            .map(String::as_str)
            .filter(|key| *key != "op" && !wants.contains(key))
            .collect();
        let mut message = format!(
            "invalid params: ops[{at}] ({kind}) is missing field {}",
            missing.join(", ")
        );
        if !unknown.is_empty() {
            message.push_str(&format!(" and has unknown field {}", unknown.join(", ")));
        }
        return Err(RpcError::new(rpc::code::INVALID_PARAMS, message));
    }
    Ok(())
}
