//! Todo reads and per-Actor history acknowledgements.
use contracts::todo::{History, ReadHistoryParams, Todo, TodoId};
use rpc::Ctx;

use super::{Todos, item};
use crate::error::Error;

impl Todos {
    pub(super) async fn get(&self, ctx: &Ctx, p: TodoId) -> Result<Todo, Error> {
        let store = self.store()?;
        let todo = store.get(p.id)?;
        let through = store.last_seq(p.id)?;
        ctx.touches
            .record_todo_read(&ctx.actor, &item(p.id), through)?;
        Ok(todo)
    }

    pub(super) async fn get_history(&self, ctx: &Ctx, p: TodoId) -> Result<History, Error> {
        let store = self.store()?;
        let rows = store.history(p.id)?;
        let read = ctx.touches.todo_read(&ctx.actor, &item(p.id))?;
        let unread = rows
            .iter()
            .find(|(change, touch)| match read {
                None => true,
                Some((_, Some(through))) => change.seq > through,
                Some((seq, None)) => *touch >= seq,
            })
            .map(|(change, _)| change.seq);
        Ok(History {
            changes: rows.into_iter().map(|(change, _)| change).collect(),
            unread,
        })
    }

    pub(super) async fn read_history(&self, ctx: &Ctx, p: ReadHistoryParams) -> Result<(), Error> {
        let store = self.store()?;
        let history = store.history(p.id)?;
        if !history.iter().any(|(change, _)| change.seq == p.through) {
            return Err(Error::InvalidParams(
                "read must acknowledge a fetched change".into(),
            ));
        }
        // A delayed acknowledgement cannot move an Actor's read backwards.
        let prior = ctx.touches.todo_read(&ctx.actor, &item(p.id))?;
        let through = prior
            .and_then(|(_, revision)| revision)
            .unwrap_or(0)
            .max(p.through);
        ctx.touches
            .record_todo_read(&ctx.actor, &item(p.id), through)?;
        Ok(())
    }
}
