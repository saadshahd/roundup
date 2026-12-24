use crate::pushes::Payload;
use crate::wake::Ending;
use contracts::message::Delivery;

use super::*;

pub(super) const MAX_BODY_BYTES: usize = 8192;
use receiver_view::send_status;

const OPEN_BOUND: u32 = 32;

const SETTLE: std::time::Duration = std::time::Duration::from_secs(3);

fn open_question(store: &Store, me: &str, from: &str) -> Result<Option<u32>, Error> {
    let all = store.list()?;
    Ok(all
        .iter()
        .rev()
        .filter(|m| m.kind == MessageKind::Question && m.from.id == from && m.to == me)
        .map(|q| q.id)
        .find(|id| {
            !all.iter()
                .any(|a| a.reply_to == Some(*id) && a.from.id == me)
        }))
}

fn ended_by_idleness(node: &RailNode) -> bool {
    node.role.door().is_some_and(|door| {
        door.can_resume
            && door
                .status
                .as_ref()
                .is_some_and(|s| s.label == contracts::agent::IDLE_END_LABEL)
    })
}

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

    pub(super) async fn send_message_with(
        &self,
        ctx: &Ctx,
        p: SendParams,
        merge: bool,
        mut payload: Payload,
        ending: Option<Ending>,
        continuation: Option<&continuation::Continue>,
    ) -> Result<Message, Error> {
        if is_receiver(&ctx.actor, &p.to) {
            return Err(Error::invalid_params(
                "a Message cannot be sent to its own sender",
            ));
        }
        if ctx.actor == Actor::daemon()
            && p.kind == MessageKind::Note
            && ending.is_none()
            && !matches!(payload, Payload::Digest { .. })
        {
            (self.inner.fault)("daemon_note")?;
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
            && ended(node)
            && !ended_by_idleness(node)
        {
            return Err(Error::conflict(format!(
                "{} cannot receive a Message: no Terminal is attached",
                p.to
            )));
        }
        let digest = matches!(payload, Payload::Digest { .. });
        let (message, merged) = {
            let mut store = self.store()?;
            if let Some(node) = &receiver_status {
                accept_receiver(&self.inner, &mut store, node)?;
            }
            store.atomically(|store| {
                let mut replaced = None;
                if let Some(reply_to) = p.reply_to
                    && store.get(reply_to)?.is_none()
                {
                    let mut text = format!("replyTo names no Message: {reply_to}");
                    if let Some(open) = open_question(store, &ctx.actor.id, &p.to)? {
                        let name = store.sender_name(&p.to)?;
                        text.push_str(&format!("; your open question from {name} is {open}"));
                    }
                    return Err(Error::invalid_params(text));
                }
                if let Some(ending) = ending {
                    self.end_inside(store, ending)?;
                }
                if let Some(c) = continuation
                    && store.accepted(c)?.is_some()
                {
                    return Err(Error::conflict("an action was already accepted"));
                }
                if !digest
                    && ending.is_none()
                    && continuation.is_none()
                    && store.count_open(&p.to)? >= OPEN_BOUND
                {
                    match (ctx.actor.kind == ActorKind::Agent)
                        .then(|| store.drop_replaced_by(&ctx.actor, &p.to))
                        .transpose()?
                        .flatten()
                    {
                        Some(id) => replaced = store.get(id)?,
                        None => {
                            let name = receiver_status.as_ref().map_or(p.to.as_str(), |n| &n.name);
                            return Err(Error::conflict(format!(
                                "{name} inbox full: {OPEN_BOUND} of {OPEN_BOUND} pending Messages; {name} must read its inbox first",
                            )));
                        }
                    }
                }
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
                if ending.is_some() {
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
                merged.extend(replaced);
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
            let finished = match delivery.0.as_mut() {
                Some(running) => tokio::time::timeout(SETTLE, running).await.is_ok(),
                None => true,
            };
            if finished {
                delivery.0 = None;
            }
        }
        if p.urgent == Some(true) && message.status == MessageStatus::Pending {
            self.store()?.mark_urgent(message.id)?;
            lock(&self.inner.urgent).insert(message.id);
        }
        let message = if !uses_inbox && message.status == MessageStatus::Pending {
            self.store()?.get(message.id)?.unwrap_or(message)
        } else {
            message
        };
        failure::with_waiting(&self.inner, message)
    }
}
