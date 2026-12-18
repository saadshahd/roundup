use crate::Error;
use contracts::message::{Message, MessageId, MessageStatus, Reason};
use contracts::{ActorKind, EventData, Verb};
use rpc::Ctx;
use rusqlite::params;

use super::receiver_view::user_drop_moves;
use super::store::{Store, text_of};
use super::{Messages, item};

impl Messages {
    pub(super) async fn drop_message(&self, ctx: &Ctx, p: MessageId) -> Result<Message, Error> {
        if ctx.actor.kind == ActorKind::Ext {
            return Err(Error::forbidden("an Extension may not drop a Message"));
        }
        let message = self.get_or_not_found(p.id)?;
        if message.status != MessageStatus::Pending || message.from.kind != ActorKind::User {
            return Err(Error::conflict(format!(
                "message {} is not a pending Message of the user",
                p.id
            )));
        }
        let moves = user_drop_moves(&self.store()?.list_pending_to(&message.to)?, p.id);
        if !moves || !self.store()?.drop_pending(p.id, Reason::Removed)? {
            return Err(Error::conflict(format!("message {} is in flight", p.id)));
        }
        ctx.touch(Verb::Wrote, &item(p.id))?;
        let dropped = self.get_or_not_found(p.id)?;
        ctx.emit(EventData::MessageDropped(dropped.clone().into()));
        Ok(dropped)
    }
}

impl Store {
    pub(crate) fn drop_pending(&self, id: u32, reason: Reason) -> Result<bool, Error> {
        let changed = self
            .db
            .execute(
                "UPDATE messages SET status = 'dropped', reason = ?2
                 WHERE id = ?1 AND status = 'pending'
                   AND NOT EXISTS(SELECT 1 FROM message_flight WHERE message_id = ?1)",
                params![id, text_of(reason)],
            )
            .map_err(Error::internal)?;
        Ok(changed == 1)
    }
}
