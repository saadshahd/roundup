//! Authenticated Message acceptance and atomic allocation.

use crate::pushes::Payload;
use contracts::message::Delivery;

use super::*;

pub(super) const MAX_BODY_BYTES: usize = 8192;
use receiver_view::send_status;

const OPEN_BOUND: u32 = 32;

/// How long a send waits on the resume and the nudge: well inside the shim's `CALL_TIMEOUT` of 10 s.
const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

/// ISE8838d: a Job the Daemon ended for idleness, which a Message resumes.
fn ended_by_idleness(node: &RailNode) -> bool {
    node.role.door().is_some_and(|door| {
        door.can_resume
            && door
                .status
                .as_ref()
                .is_some_and(|s| s.label == contracts::agent::IDLE_END_LABEL)
    })
}

/// A send's resume or nudge, run in the sender's task; dropped unfinished, it carries on in a spawned one.
struct Handoff(Option<std::pin::Pin<Box<dyn std::future::Future<Output = ()> + Send>>>);

impl Drop for Handoff {
    fn drop(&mut self) {
        if let (Some(rest), Ok(runtime)) = (self.0.take(), tokio::runtime::Handle::try_current()) {
            runtime.spawn(rest);
        }
    }
}

impl Messages {
    pub(super) async fn send(&self, ctx: &Ctx, p: SendParams) -> Result<Message, Error> {
        // B51(f): the authenticated sender hears when the inbox format is unavailable.
        let uses_inbox = inbox::is_inbox_send(&self.inner, &p);
        if uses_inbox {
            self.refuse_repeat(ctx, &p).await?;
        }
        let message = self.send_message(ctx, p, false, Payload::Note).await?;
        if uses_inbox {
            inbox::refuse_mismatch(&self.inner, &message).await?;
        }
        Ok(message)
    }

    /// B51(g): a new send is refused before allocating a Message or question chain.
    async fn refuse_repeat(&self, ctx: &Ctx, p: &SendParams) -> Result<(), Error> {
        let Ok(Some(receiver)) = self.resolve_receiver(&p.to).await else {
            return Ok(());
        };
        if self
            .store()?
            .is_inbox_repeat(&ctx.actor, &p.to, &p.body, binding(&receiver).0, None)?
        {
            return Err(Error::conflict(inbox::REPEAT));
        }
        Ok(())
    }

    /// `message.send`. `merge` makes the Message the merge of the two oldest pushed digests to
    /// `p.to`, which it drops in the same write (B22), and ignores `p.body` but for its prefix.
    pub(super) async fn send_message(
        &self,
        ctx: &Ctx,
        p: SendParams,
        merge: bool,
        payload: Payload,
    ) -> Result<Message, Error> {
        self.send_message_with(ctx, p, merge, payload, None, None)
            .await
    }

    /// `send_message`; with `wake`, the Wake request of that number is fired in the same write (B42);
    pub(super) async fn send_message_with(
        &self,
        ctx: &Ctx,
        p: SendParams,
        merge: bool,
        mut payload: Payload,
        wake: Option<u32>,
        continuation: Option<&continuation::Continue>,
    ) -> Result<Message, Error> {
        if is_receiver(&ctx.actor, &p.to) {
            return Err(Error::invalid_params(
                "a Message cannot be sent to its own sender",
            ));
        }
        let receiver_status = self.resolve_receiver(&p.to).await?;
        if p.body.is_empty() || p.body.len() > MAX_BODY_BYTES {
            return Err(Error::invalid_params(format!(
                "body must be 1 to {MAX_BODY_BYTES} bytes"
            )));
        }
        let uses_inbox = inbox::is_inbox_send(&self.inner, &p);
        if let Some(status) = &receiver_status
            && closes(status)
        {
            return Err(Error::conflict(format!(
                "{} cannot receive a Message: its Kind is {:?}",
                p.to,
                status.status()
            )));
        }
        if let Some(node) = &receiver_status
            && !uses_inbox
            && node.terminal_id().is_none()
            && !ended_by_idleness(node)
        {
            return Err(Error::conflict(format!(
                "{} cannot receive a Message: no Terminal is attached",
                p.to
            )));
        }
        // The reply-to check, the bound check and the insert run while one lock is taken, so a
        // second sender racing for the same receiver's last open slot cannot pass its own check
        // before this one's insert lands (B1).
        let digest = matches!(payload, Payload::Digest { .. });
        let (message, merged) = {
            let mut store = self.store()?;
            // Outside the transaction: a refusal keeps the drops `accept_receiver` reconciled.
            if let Some(node) = &receiver_status {
                accept_receiver(&self.inner, &mut store, node)?;
            }
            store.atomically(|store| {
                if let Some(reply_to) = p.reply_to
                    && store.get(reply_to)?.is_none()
                {
                    return Err(Error::invalid_params(format!(
                        "replyTo names no Message: {reply_to}"
                    )));
                }
                if let Some(wake) = wake {
                    self.fire_inside(store, wake)?;
                }
                if let Some(c) = continuation
                    && store.accepted(c)?.is_some()
                {
                    return Err(Error::conflict("an action was already accepted"));
                }
                if !digest
                    && wake.is_none()
                    && continuation.is_none()
                    && store.count_open(&p.to)? >= OPEN_BOUND
                {
                    return Err(Error::conflict(format!(
                        "{} already has {OPEN_BOUND} pending Messages",
                        p.to
                    )));
                }
                // B10: a Message to the user is delivered at once, whatever Routes exist; the
                // user has no `idle` for B2's pending-until-idle rule to wait on.
                let (status, reason) = if p.to == Actor::user().id {
                    (MessageStatus::Delivered, None)
                } else {
                    let route = store
                        .get_route(&ctx.actor.id, &p.to)?
                        .unwrap_or(Delivery::Auto);
                    (send_status(ctx.actor.kind == ActorKind::User, route), None)
                };
                let mut folded = Vec::new();
                let mut body = p.body.clone();
                if merge {
                    let oldest = store.open_digests(&p.to)?;
                    let [(first, first_payload), (second, second_payload), ..] = oldest.as_slice()
                    else {
                        return Err(Error::conflict("fewer than two pushed digests to merge"));
                    };
                    (body, payload) =
                        pushes::merged((first, first_payload), (second, second_payload));
                    folded = vec![first.id, second.id];
                } else if payload.is_plain_push(&p.body) {
                    // B34: a plain push of a child stands for the older ones it waits with.
                    let names = payload.names();
                    let older: Vec<(Message, Payload)> = store
                        .open_digests(&p.to)?
                        .into_iter()
                        .filter(|(m, other)| {
                            other.is_plain_push(&m.body)
                                && other.names() == names
                                && m.body != p.body
                        })
                        .collect();
                    // The push may already stand for changes it took over (an attention note).
                    let weight = payload.weight()
                        + older.iter().map(|(_, other)| other.weight()).sum::<u32>();
                    if let [entry] = payload.entries() {
                        body = pushes::counted(&digest::push_body(entry), weight);
                    }
                    if let Payload::Digest { stands_for, .. } = &mut payload {
                        *stands_for = weight;
                    }
                    folded = older.iter().map(|(m, _)| m.id).collect();
                }
                let message = store.insert(
                    &ctx.actor,
                    &p.to,
                    p.kind,
                    &body,
                    p.reply_to,
                    status,
                    reason,
                    (self.inner.clock)(),
                    receiver_status.as_ref().map_or((0, 0), binding),
                    &payload,
                )?;
                if wake.is_some() {
                    (self.inner.fault)("wake")?;
                }
                if let Some(c) = continuation {
                    store.accept_continuation(c, message.id)?;
                    (self.inner.fault)("continuation")?;
                }
                let mut merged = Vec::new();
                for id in folded {
                    if store.drop_merged(id)? {
                        merged.extend(store.get(id)?);
                    }
                }
                Ok((message, merged))
            })?
        };
        ctx.touch(Verb::Wrote, &item(message.id))?;
        ctx.emit(EventData::MessageSent(message.clone().into()));
        for folded in merged {
            ctx.emit(EventData::MessageDropped(folded.into()));
        }
        match message.status {
            MessageStatus::Delivered => {
                ctx.emit(EventData::MessageDelivered(message.clone().into()))
            }
            MessageStatus::Dropped => ctx.emit(EventData::MessageDropped(message.clone().into())),
            MessageStatus::Pending => {}
        }
        // The Status read before the insert may be stale: an `idle` that landed between that read
        // and the insert found nothing pending and no other will follow. Read it again now that
        // the Message is stored; an `idle` after this read finds the Message itself.
        // B9724: the answer waits on the stored Message, not on a slow resume or nudge.
        if message.status == MessageStatus::Pending && receiver_status.is_some() {
            let resume = receiver_status
                .as_ref()
                .filter(|n| ended_by_idleness(n))
                .map(|n| n.id.clone());
            let inner = Arc::clone(&self.inner);
            let to = p.to.clone();
            let mut delivery = Handoff(Some(Box::pin(crate::pushes::carrying_ledger_hold(
                async move {
                    if let Some(job) = resume {
                        // ISE8838d: the Job's session ended idle; resume it, then `idle` delivers.
                        let ctx = Ctx {
                            actor: Actor::user(),
                            bus: inner.bus.clone(),
                            touches: Arc::clone(&inner.touches),
                        };
                        let id = serde_json::json!({"id": job});
                        if let Err(err) = inner.agents.call(&ctx, "agent.resume", id).await {
                            log::warn!("resume of {job} for a Message failed: {err}");
                        }
                    }
                    nudge(&inner, &to).await;
                },
            ))));
            // A quick receiver is still answered with its delivered Message; a slow one, or a sender
            // that hangs up, hands the rest to a spawned task.
            let finished = match delivery.0.as_mut() {
                Some(running) => tokio::time::timeout(SETTLE, running).await.is_ok(),
                None => true,
            };
            if finished {
                delivery.0 = None;
            }
        }
        let message = if !uses_inbox && message.status == MessageStatus::Pending {
            self.store()?.get(message.id)?.unwrap_or(message)
        } else {
            message
        };
        Ok(failure::with_waiting(&self.inner, message))
    }
}
