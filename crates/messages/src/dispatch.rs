use super::*;

impl Messages {
    pub(super) async fn get(&self, ctx: &Ctx, p: MessageId) -> Result<Message, Error> {
        let message = self.get_or_not_found(p.id)?;
        require_readable(ctx, &message)?;
        ctx.touch(Verb::Read, &item(p.id))?;
        failure::with_waiting(&self.inner, message)
    }

    pub(super) async fn list(&self, ctx: &Ctx, p: ListParams) -> Result<Vec<Message>, Error> {
        let mut messages = match &p.id {
            Some(door) => self.store()?.thread(door)?,
            None => self.store()?.list()?,
        };
        if let Some(to) = &p.to {
            messages.retain(|message| &message.to == to);
        }
        if let Some(status) = p.status {
            messages.retain(|message| message.status == status);
        }
        if ctx.actor.kind != ActorKind::User {
            messages.retain(|message| {
                is_sender(message, &ctx.actor) || is_receiver(&ctx.actor, &message.to)
            });
        }
        messages
            .into_iter()
            .map(|m| failure::with_waiting(&self.inner, m))
            .collect()
    }
}

fn require_readable(ctx: &Ctx, message: &Message) -> Result<(), Error> {
    if ctx.actor.kind == ActorKind::User
        || is_sender(message, &ctx.actor)
        || is_receiver(&ctx.actor, &message.to)
    {
        return Ok(());
    }
    Err(Error::forbidden(format!(
        "{} may not read message {}; it is between {} and {}",
        ctx.actor.id, message.id, message.from.id, message.to
    )))
}

fn is_sender(message: &Message, actor: &Actor) -> bool {
    message.from.kind == actor.kind && message.from.id == actor.id
}

pub(super) fn is_receiver(actor: &Actor, to: &str) -> bool {
    matches!(actor.kind, ActorKind::Agent | ActorKind::User) && actor.id == to
}

pub(super) fn item(id: u32) -> String {
    format!("message:{id}")
}

fn require_kind(value: &Value) -> Result<(), RpcError> {
    let refusal = |why: &str| {
        RpcError::from(Error::invalid_params(format!(
            "kind {why} `note` or `question`"
        )))
    };
    match value.get("kind") {
        Some(Value::String(kind)) if kind == "note" || kind == "question" => Ok(()),
        Some(_) => Err(refusal("must be")),
        None => Ok(()),
    }
}

fn require_body(value: &Value) -> Result<(), RpcError> {
    const TAKEN: [&str; 5] = ["to", "kind", "body", "replyTo", "urgent"];
    let Some(fields) = value.as_object() else {
        return Ok(());
    };
    if fields.contains_key("body") {
        return Ok(());
    }
    let mut message = String::from(
        "missing field `body`; the Message's words go in `body` and the Recipient's id in `to`, not `text` or `message`",
    );
    let stray: Vec<String> = fields
        .keys()
        .filter(|name| !TAKEN.contains(&name.as_str()))
        .map(|name| format!("`{name}`"))
        .collect();
    if !stray.is_empty() {
        message.push_str(&format!("; this method does not take {}", stray.join(", ")));
    }
    Err(RpcError::from(Error::invalid_params(message)))
}

#[async_trait]
impl Module for Messages {
    fn namespaces(&self) -> &'static [&'static str] {
        &["message"]
    }

    fn revision(&self) -> Option<u64> {
        storage::revision(&self.store().ok()?.db).ok()
    }

    async fn call(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        start_listener(&self.inner);
        let result = guarded(method, self.dispatch(ctx, method, value)).await;
        match result {
            Ok(Ok(value)) => Ok(value),
            Ok(Err(err)) => {
                if err.code == code::INTERNAL {
                    log_failure(method, &err.message);
                }
                Err(err)
            }
            Err(cause) => Err(RpcError::internal(format!("{method} failed: {cause}"))),
        }
    }
}

impl Messages {
    async fn dispatch(&self, ctx: &Ctx, method: &str, value: Value) -> Result<Value, RpcError> {
        trip(&self.inner, method)?;
        if method == "message.send" {
            require_kind(&value)?;
            require_body(&value)?;
        }
        contracts::messages_methods!(rpc::dispatch_methods, Messages, self, ctx, method, value)
    }
}

impl Messages {
    pub fn thread(&self, door: &str) -> Result<Vec<Message>, Error> {
        self.store()?.thread(door)
    }
}

impl Messages {
    pub fn last_question_from(&self, agent: &str) -> Result<Option<Message>, Error> {
        Ok(self.store()?.questions_from(agent, true)?.pop())
    }

    pub fn questions_from(&self, agent: &str) -> Result<Vec<Message>, Error> {
        self.store()?.questions_from(agent, false)
    }

    pub fn replies_to(&self, id: u32) -> Result<Vec<Message>, Error> {
        self.store()?.replies_to(id)
    }

    pub fn pending(&self) -> Result<Vec<Message>, Error> {
        self.store()?.pending_all()
    }
}

impl Messages {
    pub fn history(&self) -> Result<Vec<Message>, Error> {
        self.store()?.list()
    }

    pub fn replies(&self) -> Result<Vec<Message>, Error> {
        self.store()?.replies()
    }

    pub fn carry(&self, ids: &[u32], replacement: &str) -> Result<(), Error> {
        let mut store = self.store()?;
        for id in ids {
            store.moved.insert(*id, replacement.to_owned());
        }
        Ok(())
    }

    pub fn unread_by(&self, agent: &str) -> Result<Vec<Message>, Error> {
        let mut dropped = self.store()?.list()?;
        dropped.retain(|m| {
            m.to == agent
                && (m.status == contracts::message::MessageStatus::Pending
                    || (m.status == contracts::message::MessageStatus::Dropped
                        && m.reason == Some(contracts::message::Reason::ReceiverGone)))
        });
        Ok(dropped)
    }
}

impl Messages {
    pub fn find(&self, id: u32) -> Result<Option<Message>, Error> {
        self.store()?.get(id)
    }

    pub(super) fn get_or_not_found(&self, id: u32) -> Result<Message, Error> {
        self.store()?
            .get(id)?
            .ok_or_else(|| Error::not_found(format!("message {id}")))
    }
}
