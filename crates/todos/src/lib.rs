mod comments;
mod cycle;
mod deletion;
mod dispatch;
mod error;
mod handoff;
mod history;
mod kill;
mod lease;
mod moving;
mod placement;
mod question;
mod references;
mod report;
#[doc(hidden)]
mod store;
mod values;

use std::path::Path;
use std::sync::Mutex;

use async_trait::async_trait;
use contracts::EventData;
pub use error::Error;
pub use kill::Kill;
pub use lease::{Judge, LEASE_MS, Lapsed, Lease};
pub use moving::Landing;
pub use question::Notice;
pub use report::{Reports, Writer};
use rpc::{Bus, Ctx, Module, OpenError, RpcError};
use serde_json::Value;
use store::{Store, item};

pub struct Todos {
    store: Mutex<Store>,
    pr_reads: Mutex<std::collections::HashMap<u32, std::time::Instant>>,
    notices: Mutex<Vec<Notice>>,
}

pub const PR_READS_PER_CALL: usize = 20;
const PR_READ_GAP: std::time::Duration = std::time::Duration::from_secs(60);

impl Todos {
    pub fn open(dir: &Path, _bus: Bus) -> Result<Self, OpenError> {
        Self::open_store(dir)
    }

    pub fn remove_workstream(
        &self,
        db: &rusqlite::Connection,
        id: &str,
        actor: &contracts::Actor,
        removal: &mut contracts::agent::Removal,
        scope: contracts::agent::RemoveScope,
    ) -> Result<Vec<EventData>, Error> {
        self.store()?
            .remove_workstream(db, id, actor, removal, scope)
    }

    pub fn list_all(&self) -> Result<Vec<contracts::todo::Todo>, RpcError> {
        Ok(self.store()?.list()?)
    }

    pub fn any_unassigned_homed(&self) -> Result<bool, RpcError> {
        Ok(self.store()?.any_unassigned_homed()?)
    }

    pub fn list_through(db: &rusqlite::Connection) -> Result<Vec<contracts::todo::Todo>, RpcError> {
        Ok(store::list_in(db)?)
    }

    pub fn thread(&self, id: u32) -> Result<Vec<contracts::todo::Comment>, RpcError> {
        Ok(self.store()?.comments(id)?)
    }

    pub async fn read(&self, ctx: &Ctx, id: u32) -> Result<contracts::todo::Todo, RpcError> {
        Ok(self.get(ctx, contracts::todo::TodoId { id }).await?)
    }

    pub fn asked_by(&self, id: u32, asker: &str) -> bool {
        self.store()
            .ok()
            .and_then(|s| s.open_question(id).ok().flatten())
            .is_some_and(|open| open.asker.id == asker)
    }

    pub async fn answer_open(
        &self,
        ctx: &Ctx,
        asker: &str,
        id: u32,
        text: &str,
    ) -> Result<bool, RpcError> {
        if !self.asked_by(id, asker) {
            return Ok(false);
        }
        let params = contracts::todo::AnswerParams {
            id,
            text: Some(text.to_owned()),
            choice: None,
        };
        self.answer(ctx, params).await?;
        Ok(true)
    }

    pub async fn set_home(
        &self,
        ctx: &Ctx,
        id: u32,
        home: Option<String>,
    ) -> Result<contracts::todo::Todo, RpcError> {
        Ok(self
            .move_to(ctx, contracts::todo::MoveParams { id, home })
            .await?)
    }

    pub async fn set_owner(
        &self,
        ctx: &Ctx,
        id: u32,
        owner: Option<contracts::Actor>,
    ) -> Result<contracts::todo::Todo, RpcError> {
        let assign = contracts::todo::AssignParams {
            id,
            owner: owner.map(contracts::common::Owner::Actor),
            expected_change: None,
        };
        Ok(self.assign(ctx, assign).await?)
    }

    pub fn pr_to_read(&self, id: u32) -> Result<u32, RpcError> {
        let todo = self.store()?.get(id)?;
        let pr = todo
            .pr
            .ok_or_else(|| RpcError::conflict(format!("todo {id} links no pull request")))?;
        self.stamp_pr_read(id)?;
        Ok(pr)
    }

    pub fn prs_to_read(&self) -> Result<Vec<(u32, u32)>, RpcError> {
        let now = std::time::Instant::now();
        let due: Vec<(u32, u32)> = {
            let reads = self
                .pr_reads
                .lock()
                .map_err(|_| Error::internal("poisoned"))?;
            self.store()?
                .list()?
                .into_iter()
                .filter(|todo| !todo.done)
                .filter_map(|todo| todo.pr.map(|pr| (todo.id, pr)))
                .filter(|(id, _)| {
                    reads
                        .get(id)
                        .is_none_or(|at| now.duration_since(*at) >= PR_READ_GAP)
                })
                .take(PR_READS_PER_CALL)
                .collect()
        };
        for (id, _) in &due {
            self.stamp_pr_read(*id)?;
        }
        Ok(due)
    }

    fn stamp_pr_read(&self, id: u32) -> Result<(), Error> {
        self.pr_reads
            .lock()
            .map_err(|_| Error::internal("poisoned"))?
            .insert(id, std::time::Instant::now());
        Ok(())
    }

    pub fn open_prs(&self) -> Vec<u32> {
        self.store()
            .and_then(|store| store.list())
            .map(|todos| {
                todos
                    .into_iter()
                    .filter(|todo| !todo.done)
                    .filter_map(|todo| todo.pr)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn linked_open(&self, pr: u32) -> Vec<u32> {
        self.store()
            .and_then(|store| store.list())
            .map(|todos| {
                todos
                    .into_iter()
                    .filter(|todo| !todo.done && todo.pr == Some(pr))
                    .map(|todo| todo.id)
                    .collect()
            })
            .unwrap_or_default()
    }

    pub fn extension_holds_pr(&self, pr: u32) -> bool {
        self.store()
            .and_then(|store| store.list())
            .map(|todos| {
                todos.into_iter().any(|todo| {
                    !todo.done
                        && todo.pr == Some(pr)
                        && todo
                            .owner
                            .is_some_and(|owner| owner.kind == contracts::ActorKind::Ext)
                })
            })
            .unwrap_or(false)
    }

    pub fn open_pr_todos_of(&self, actor: &str) -> Vec<u32> {
        let Ok(store) = self.store() else {
            return Vec::new();
        };
        store
            .list()
            .unwrap_or_default()
            .into_iter()
            .filter(|todo| !todo.done && todo.pr.is_some())
            .filter(|todo| {
                todo.owner.as_ref().is_some_and(|owner| owner.id == actor)
                    || store
                        .open_question(todo.id)
                        .ok()
                        .flatten()
                        .is_some_and(|open| open.asker.id == actor)
            })
            .map(|todo| todo.id)
            .collect()
    }

    pub fn pr_holder(&self, id: u32) -> Option<(contracts::Actor, u64)> {
        let store = self.store().ok()?;
        match store.get(id).ok()?.owner {
            Some(owner) if owner.kind == contracts::ActorKind::Ext => store
                .lease(id)
                .ok()
                .flatten()
                .map(|lease| (lease.holder, lease.hold)),
            _ => store
                .open_question(id)
                .ok()
                .flatten()
                .filter(|open| open.asker.kind == contracts::ActorKind::Ext)
                .map(|open| (open.asker, open.hold)),
        }
    }

    pub fn tell_pr(
        &self,
        id: u32,
        holder: Option<(contracts::Actor, u64)>,
        report: contracts::extension::PrReport,
    ) -> bool {
        let Some((holder, hold)) = holder else {
            return false;
        };
        self.notify(Notice {
            holder,
            todo: id,
            hold,
            event: contracts::extension::TodoEvent::Pr,
            answer: None,
            ready: None,
            pr: Some(report),
        })
        .is_ok()
    }

    pub async fn complete_merged(
        &self,
        ctx: &Ctx,
        id: u32,
        pr: u32,
        merged_at: &str,
    ) -> Result<Option<contracts::todo::Todo>, RpcError> {
        Ok(self.complete_by_merge(ctx, id, pr, merged_at).await?)
    }

    pub fn refs(&self, id: u32) -> Result<Vec<String>, Error> {
        self.read_refs(id)
    }
}

#[async_trait]
impl Module for Todos {
    fn namespaces(&self) -> &'static [&'static str] {
        &["todo"]
    }

    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        self.dispatch(ctx, method, value).await
    }

    fn revision(&self) -> Option<u64> {
        storage::revision(&self.store().ok()?.db).ok()
    }
}

#[cfg(test)]
mod tests;
