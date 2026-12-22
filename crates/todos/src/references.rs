use contracts::todo::{RefParams, Todo, TodoId};
use contracts::{EventData, Verb};
use rpc::Ctx;

use super::{Todos, item};
use crate::error::Error;

impl Todos {
    pub(super) async fn add_ref(&self, ctx: &Ctx, p: RefParams) -> Result<Todo, Error> {
        let link = pads::reference::parse(&p.url)
            .map_err(|why| Error::InvalidParams(format!("not a Pad link: {why}")))?;
        let store = self.store()?;
        if store.add_ref(p.id, &link.target(), &p.url)? {
            ctx.touch(Verb::Wrote, &item(p.id))?;
            ctx.emit(EventData::TodoRefAdded(TodoId { id: p.id }));
        }
        store.get(p.id)
    }

    pub(super) async fn remove_ref(&self, ctx: &Ctx, p: RefParams) -> Result<Todo, Error> {
        let link = pads::reference::parse(&p.url)
            .map_err(|why| Error::InvalidParams(format!("not a Pad link: {why}")))?;
        let store = self.store()?;
        if store.remove_ref(p.id, &link.target())? {
            ctx.touch(Verb::Wrote, &item(p.id))?;
            ctx.emit(EventData::TodoRefRemoved(TodoId { id: p.id }));
        }
        store.get(p.id)
    }
    pub(super) fn read_refs(&self, id: u32) -> Result<Vec<String>, Error> {
        let store = self.store()?;
        store.get(id)?;
        store.refs(id)
    }
}
