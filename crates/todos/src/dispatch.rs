//! RPC method dispatch for Todos.
use rpc::{Ctx, RpcError};
use serde_json::Value;

use super::Todos;
use crate::error::Error;
use contracts::common::Owner;
use contracts::todo::{Handed, ListParams, TodoRow};

impl Todos {
    pub(super) async fn dispatch(
        &self,
        ctx: &Ctx,
        method: &str,
        value: Value,
    ) -> Result<Value, RpcError> {
        contracts::todos_methods!(rpc::dispatch_methods, Todos, self, ctx, method, value)
    }

    async fn list(&self, _ctx: &Ctx, params: Option<ListParams>) -> Result<Vec<TodoRow>, Error> {
        let ListParams { owner, done, limit } = params.unwrap_or_default();
        if limit.is_some_and(|limit| !(1..=500).contains(&limit)) {
            return Err(Error::InvalidParams("limit is 1 to 500".into()));
        }
        let owner = owner
            .map(Owner::into_actor)
            .transpose()
            .map_err(|why| Error::InvalidParams(why.to_string()))?;
        Ok(self
            .store()?
            .list()?
            .into_iter()
            .filter(|todo| done.is_none_or(|done| todo.done == done))
            .filter(|todo| {
                owner
                    .as_ref()
                    .is_none_or(|owner| todo.owner.as_ref() == Some(owner))
            })
            .take(limit.map_or(usize::MAX, |limit| limit as usize))
            .map(Into::into)
            .collect())
    }

    async fn list_handed(&self, _ctx: &Ctx) -> Result<Vec<Handed>, Error> {
        self.store()?.list_handed()
    }
}
