use contracts::todo::{AssignParams, MoveParams, ReorderParams, Todo};
use contracts::{EventData, Verb};
use rpc::Ctx;

use super::{Notice, Todos, item};
use crate::error::Error;

impl Todos {
    pub(super) async fn move_to(&self, ctx: &Ctx, p: MoveParams) -> Result<Todo, Error> {
        let store = self.store()?;
        let todo = store.get(p.id)?;
        if todo.home == p.home {
            return Ok(todo);
        }
        let todo = store.set_home(p.id, p.home.as_deref())?;
        ctx.touch(Verb::Wrote, &item(p.id))?;
        ctx.emit(EventData::TodoUpdated(todo.clone().into()));
        Ok(todo)
    }

    pub(super) async fn assign(&self, ctx: &Ctx, p: AssignParams) -> Result<Todo, Error> {
        let owner = p
            .owner
            .map(contracts::common::Owner::into_actor)
            .transpose()
            .map_err(|error| Error::InvalidParams(error.to_string()))?;
        let store = self.store()?;
        let todo = store.get(p.id)?;
        if todo.owner == owner {
            store.require_change(p.id, p.expected_change)?;
            return Ok(todo);
        }
        let asked = store.open_question(p.id)?;
        let before = store.lease(p.id)?;
        let todo = store.set_owner(
            p.id,
            owner.as_ref(),
            p.expected_change,
            ctx.touches.sequence()?,
            &ctx.actor,
        )?;
        let now = store.lease(p.id)?;
        let before_hold = before.as_ref().map(|lease| lease.hold);
        if let Some(old) = before.filter(|old| {
            old.holder != ctx.actor && now.as_ref().map(|lease| lease.hold) != Some(old.hold)
        }) {
            self.notify(Notice {
                holder: old.holder,
                todo: p.id,
                hold: old.hold,
                event: contracts::extension::TodoEvent::Taken,
                answer: None,
                ready: None,
                pr: None,
            })?;
        }
        if let Some(new) = now.filter(|new| Some(new.hold) != before_hold) {
            self.notify(Notice {
                holder: new.holder,
                todo: p.id,
                hold: new.hold,
                event: contracts::extension::TodoEvent::Owned,
                answer: None,
                ready: None,
                pr: None,
            })?;
        }
        if let Some(asked) = asked.filter(|asked| Some(&asked.asker) != owner.as_ref()) {
            self.notify(Notice {
                holder: asked.asker,
                todo: p.id,
                hold: asked.hold,
                event: contracts::extension::TodoEvent::Taken,
                answer: None,
                ready: None,
                pr: None,
            })?;
        }
        ctx.touch(Verb::Wrote, &item(p.id))?;
        ctx.emit(EventData::TodoUpdated(todo.clone().into()));
        Ok(todo)
    }

    pub(super) async fn reorder(&self, ctx: &Ctx, p: ReorderParams) -> Result<Todo, Error> {
        let store = self.store()?;
        let todo = store.get(p.id)?;
        if let Some(before) = p.before {
            store.get(before)?;
            if before == p.id {
                return Err(Error::Conflict(format!(
                    "todo {} cannot go before itself",
                    p.id
                )));
            }
        }
        if store.successor(p.id)? == p.before {
            return Ok(todo);
        }
        let todo = store.reorder(p.id, p.before)?;
        ctx.touch(Verb::Wrote, &item(p.id))?;
        ctx.emit(EventData::TodoUpdated(todo.clone().into()));
        Ok(todo)
    }
}
