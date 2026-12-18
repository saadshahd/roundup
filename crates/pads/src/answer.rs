use super::*;
use contracts::ActorKind;
use contracts::message::Message;
use tokio::sync::broadcast::error::RecvError;

impl Pads {
    /// PA23: a reply to an Agent answers the needs that Agent set before it, wherever the user
    /// answered. Answers the names of the Pads it cleared.
    pub fn clear_answered(&self, ctx: &Ctx, reply: &Message) -> Result<Vec<String>, Error> {
        let store = self.store()?;
        let mut cleared = Vec::new();
        for pad in store.list().map_err(Error::internal)? {
            let Some(need) = &pad.need else { continue };
            if need.by.kind == ActorKind::Agent && need.by.id == reply.to && need.at <= reply.at {
                found(store.set_need(&pad.name, None), &pad.name)?;
                ctx.emit(EventData::PadChanged(PadName {
                    name: pad.name.clone(),
                }));
                cleared.push(pad.name);
            }
        }
        Ok(cleared)
    }

    /// PA23: clear needs from every Message that replies to an Agent, until the Pads end.
    pub fn start_answer_clear(self: &std::sync::Arc<Self>, ctx: Ctx) {
        let pads = std::sync::Arc::downgrade(self);
        let mut events = ctx.bus.subscribe();
        tokio::spawn(async move {
            loop {
                match events.recv().await {
                    Ok(event) => {
                        let EventData::MessageSent(reply) = event.data else {
                            continue;
                        };
                        if reply.reply_to.is_none() {
                            continue;
                        }
                        let Some(pads) = pads.upgrade() else { break };
                        if let Err(err) = pads.clear_answered(&ctx, &reply) {
                            log::warn!("answered Pad needs not cleared: {err}");
                        }
                    }
                    Err(RecvError::Lagged(_)) => {}
                    Err(RecvError::Closed) => break,
                }
            }
        });
    }
}
