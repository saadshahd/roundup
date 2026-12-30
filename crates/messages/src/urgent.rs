use super::*;

impl Messages {
    pub(super) async fn take_urgent(
        &self,
        ctx: &Ctx,
        p: contracts::agent::NodeId,
    ) -> Result<contracts::message::Urgent, Error> {
        if !is_receiver(&ctx.actor, &p.id) {
            return Err(Error::forbidden(format!(
                "{} may not take urgent Messages for {}",
                ctx.actor.id, p.id
            )));
        }
        let waiting: Vec<u32> = lock(&self.inner.urgent).iter().copied().collect();
        if waiting.is_empty() {
            return Ok(contracts::message::Urgent::default());
        }
        let _delivery = self.inner.delivery.write().await;
        let mut taken = Vec::new();
        let mut lines = Vec::new();
        {
            let mut store = self.store()?;
            for id in waiting {
                let Some(message) = store.get(id)? else {
                    lock(&self.inner.urgent).remove(&id);
                    continue;
                };
                if message.to != p.id {
                    continue;
                }
                if message.status != MessageStatus::Pending {
                    lock(&self.inner.urgent).remove(&id);
                    continue;
                }
                if lock(&self.inner.typing).contains(&id) || store.in_flight(id)? {
                    continue;
                }
                if let Some(delivered) = store.deliver_urgent(id)? {
                    lock(&self.inner.urgent).remove(&id);
                    let from = store.sender_name(&delivered.from.id)?;
                    lines.push(format!(
                        "Urgent Message {} from {from}: {}",
                        id, delivered.body
                    ));
                    taken.push(delivered);
                }
            }
        }
        for message in taken {
            ctx.emit(EventData::MessageDelivered(message.into()));
        }
        let interrupted = match self.inner.inbox.get() {
            Some(inbox) if !lines.is_empty() => inbox.take_door_interrupt(&p.id).await,
            _ => false,
        };
        if interrupted {
            lines.insert(0, agents::DOOR_INTERRUPT_LINE.to_owned());
        }
        Ok(contracts::message::Urgent {
            text: lines.join("\n"),
        })
    }
}
