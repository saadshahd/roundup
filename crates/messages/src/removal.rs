use crate::Error;
use contracts::message::{Message, MessageId, MessageStatus, Reason};
use contracts::{ActorKind, EventData, Verb};
use rpc::Ctx;
use rusqlite::params;

use super::receiver_view::user_drop_moves;
use super::store::{Store, text_of};
use super::{Messages, failure, item, lock};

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

    pub(super) async fn drop_unsent(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<Vec<Message>, Error> {
        self.drop_where(ctx, &p.id, Reason::Removed, |store, id| {
            Ok(!store.in_flight(id)? || !failure::may_arrive(&self.inner, &p.id, id))
        })
        .await
    }

    pub async fn withdraw_first_order(&self, ctx: &Ctx, agent: &str) -> Result<(), Error> {
        self.drop_where(ctx, agent, Reason::Replaced, Store::is_first_order)
            .await
            .map(drop)
    }

    async fn drop_where(
        &self,
        ctx: &Ctx,
        agent: &str,
        reason: Reason,
        drops: impl Fn(&Store, u32) -> Result<bool, Error>,
    ) -> Result<Vec<Message>, Error> {
        let _delivery = self.inner.delivery.write().await;
        let dropped = self.store()?.atomically(|store| {
            let mut dropped = Vec::new();
            for message in store.list_pending_to(agent)? {
                if !drops(store, message.id)? {
                    continue;
                }
                store.clear_flight(message.id)?;
                if store.drop_pending(message.id, reason)? {
                    dropped.push(message.id);
                }
            }
            dropped
                .iter()
                .map(|id| {
                    store
                        .get(*id)?
                        .ok_or_else(|| Error::internal("a dropped Message vanished"))
                })
                .collect::<Result<Vec<_>, _>>()
        })?;
        {
            let mut written = lock(&self.inner.inbox_written);
            for message in &dropped {
                written.remove(&message.id);
            }
        }
        failure::forget_settled(&self.inner)?;
        failure::settle(&self.inner, agent)?;
        for message in &dropped {
            ctx.touch(Verb::Wrote, &item(message.id))?;
            ctx.emit(EventData::MessageDropped(message.clone().into()));
        }
        Ok(dropped)
    }
}

impl Store {
    fn is_first_order(&self, id: u32) -> Result<bool, Error> {
        self.db
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM instruction_deliveries WHERE first = 1 AND ?1 IN (message, stored))",
                [id],
                |row| row.get(0),
            )
            .map_err(Error::internal)
    }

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
