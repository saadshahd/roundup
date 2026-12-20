//! H7200: `agent.handoff` starts a builder in its caller's place; the caller ends after its reply.
use crate::*;
use contracts::agent::{HandoffParams, NodeKind, PickUpFailure, PickUpResult, PickedUp, RailNode};

/// A handoff whose builder runs and whose caller is yet to end or restart (H7200b).
pub(crate) struct Pending {
    caller: String,
    builder: String,
    mode: bool,
}

impl Daemon {
    /// H7200a: only an Agent hands off, and only itself.
    pub(crate) async fn handoff(
        &self,
        actor: &Actor,
        p: HandoffParams,
    ) -> Result<RailNode, RpcError> {
        if actor.kind != ActorKind::Agent {
            return Err(RpcError::forbidden(
                "handoff acts only on its caller: an Agent hands itself off",
            ));
        }
        let ctx = self.ctx(actor.clone());
        let _: contracts::pad::Pad = self
            .reader()
            .call("pad", "pad.read", json!({"name": p.pad}), actor.clone())
            .await?;
        let caller = self
            .rail()
            .await?
            .into_iter()
            .find(|n| n.id == actor.id)
            .ok_or_else(|| RpcError::not_found(&actor.id))?;
        let mode = caller.mode_prompt().is_some();
        let settled = self.settled_answers(&actor.id).await;
        let builder = self
            .agents
            .start_handoff(&ctx, p.order, &p.pad, &settled)
            .await?;
        self.inherit_todos(&actor.id, &builder.id).await;
        self.handoffs.lock().push(Pending {
            caller: actor.id.clone(),
            builder: builder.id.clone(),
            mode,
        });
        Ok(builder)
    }

    async fn inherit_todos(&self, from: &str, to: &str) {
        let reader = self.reader();
        let todos: Vec<contracts::todo::TodoRow> = match reader
            .call("todo", "todo.list", Value::Null, Actor::daemon())
            .await
        {
            Ok(todos) => todos,
            Err(err) => {
                log::warn!("rupd: Todos of {from} for {to}: {}", err.message);
                return;
            }
        };
        let owner = json!({"kind": "agent", "id": to, "parent": null});
        for todo in todos.iter().filter(|todo| {
            !todo.done
                && todo
                    .owner
                    .as_ref()
                    .is_some_and(|o| o.kind == ActorKind::Agent && o.id == from)
        }) {
            let assigned: Result<contracts::todo::Todo, RpcError> = reader
                .call(
                    "todo",
                    "todo.assign",
                    json!({"id": todo.id, "owner": owner}),
                    Actor::daemon(),
                )
                .await;
            if let Err(err) = assigned {
                log::warn!("rupd: Todo {} for {to}: {}", todo.id, err.message);
            }
        }
    }

    async fn settled_answers(&self, id: &str) -> Vec<String> {
        use contracts::message::MessageKind;
        let Some(messages) = self.sender.get() else {
            return Vec::new();
        };
        let doors: Vec<String> = match self.rail().await {
            Ok(rail) => rail
                .iter()
                .filter(|node| node.kind() == NodeKind::Workstream)
                .map(|node| node.id.clone())
                .collect(),
            Err(_) => Vec::new(),
        };
        let history = messages.history().unwrap_or_default();
        history
            .iter()
            .filter(|q| {
                q.from.id == id
                    && q.kind == MessageKind::Question
                    && q.reply_to.is_none()
                    && (q.to == Actor::user().id || doors.contains(&q.to))
            })
            .map(|q| {
                let mut entry = format!("\n- asked {}: {}", q.to, q.body);
                let replies: Vec<_> = history
                    .iter()
                    .filter(|r| {
                        r.reply_to == Some(q.id)
                            && (r.from.kind == ActorKind::User || r.from.id == q.to)
                    })
                    .collect();
                if replies.is_empty() {
                    entry.push_str("\n  - still open: no reply from the Door yet");
                }
                for reply in replies {
                    entry.push_str(&format!("\n  - the Door replied: {}", reply.body));
                }
                entry
            })
            .collect()
    }

    /// H7200b, H7200e: once the caller's reply is sent, end it, or restart it when it is a Mode.
    pub(crate) async fn finish_handoff(&self, caller: &str) {
        let done: Vec<Pending> = {
            let mut pending = self.handoffs.lock();
            let (done, rest) = std::mem::take(&mut *pending)
                .into_iter()
                .partition(|handoff| handoff.caller == caller);
            *pending = rest;
            done
        };
        for handoff in done {
            let ended = if handoff.mode {
                let request = format!("handoff:{}", handoff.builder);
                let restart =
                    serde_json::from_value(json!({"id": handoff.caller, "request": request}));
                match restart {
                    Ok(restart) => self.restart_mode(&Actor::user(), restart).await.map(drop),
                    Err(err) => Err(RpcError::internal(err)),
                }
            } else {
                self.agents.end_caller(Actor::user(), &handoff.caller).await
            };
            if let Err(err) = ended {
                log::warn!("rupd: handoff of {}: {}", handoff.caller, err.message);
            }
        }
    }
}

impl Daemon {
    /// PU2, PU4: the user starts an exited Agent, or every one under a scope, afresh from its
    /// pickup note `note-<id>`.
    pub(crate) async fn pick_up(
        &self,
        actor: &Actor,
        p: contracts::agent::PickUpParams,
    ) -> Result<PickUpResult, RpcError> {
        match (p.id, p.scope) {
            (Some(id), None) => self
                .pick_up_one(actor, &id, false)
                .await
                .map(|node| PickUpResult::One(Box::new(node))),
            (None, Some(scope)) => self
                .pick_up_scope(actor, &scope)
                .await
                .map(PickUpResult::Many),
            _ => Err(RpcError::new(
                rpc::code::INVALID_PARAMS,
                "pick up takes an id or a scope, not both",
            )),
        }
    }

    async fn pick_up_one(
        &self,
        actor: &Actor,
        id: &str,
        briefing: bool,
    ) -> Result<RailNode, RpcError> {
        self.agents.pickable(id)?;
        let pad = format!("note-{id}");
        let read = self
            .reader()
            .call("pad", "pad.read", json!({"name": pad}), actor.clone())
            .await;
        let note: contracts::pad::Pad = match read {
            Err(err) if err.code == rpc::code::NOT_FOUND => {
                self.write_note_from_conversation(actor, id, &pad).await?
            }
            read => read?,
        };
        let (text, carry) = with_unread(self.sender.get(), id, note.text);
        let moved = |node: &RailNode, details: &str| carry.moved(node, details);
        let node = self
            .agents
            .start_pickup(
                &self.ctx(actor.clone()),
                id,
                &pad,
                &text,
                briefing,
                Some(&moved),
            )
            .await?;
        self.inherit_todos(id, &node.id).await;
        Ok(node)
    }

    /// PU6: an Agent stopped before notes existed has none; Haiku writes it from the saved
    /// conversation, once, into `pad` in the Agent's Workstream.
    async fn write_note_from_conversation(
        &self,
        actor: &Actor,
        id: &str,
        pad: &str,
    ) -> Result<contracts::pad::Pad, RpcError> {
        let text = self.agents.note_from_conversation(id).await?;
        let home = {
            let rail = self.rail().await?;
            crate::rail_index::RailIndex::new(&rail)
                .workstream_of(id)
                .map(|node| node.id.clone())
        };
        let reader = self.reader();
        let made: contracts::pad::Pad = reader
            .call(
                "pad",
                "pad.create",
                json!({"name": pad, "text": text}),
                actor.clone(),
            )
            .await?;
        match home {
            Some(home) => {
                reader
                    .call(
                        "pad",
                        "pad.move",
                        json!({"name": pad, "home": home}),
                        actor.clone(),
                    )
                    .await
            }
            None => Ok(made),
        }
    }

    fn reported(&self, id: &str) -> bool {
        crate::context_handoff::reported(&self.rail, self.sender.get(), id)
    }

    /// PU4: PU2 once for each exited Agent with a note under `scope`; a failure stops no other.
    async fn pick_up_scope(&self, actor: &Actor, scope: &str) -> Result<PickedUp, RpcError> {
        let rail = self.rail().await?;
        let index = crate::rail_index::RailIndex::new(&rail);
        let mut done = PickedUp {
            started: Vec::new(),
            failed: Vec::new(),
        };
        for node in rail
            .iter()
            .filter(|n| n.kind() == NodeKind::Agent && index.is_under(n, scope))
        {
            if self.agents.pickable(&node.id).is_err() || self.reported(&node.id) {
                continue;
            }
            let noted = self
                .reader()
                .call::<contracts::pad::Pad>(
                    "pad",
                    "pad.read",
                    json!({"name": format!("note-{}", node.id)}),
                    actor.clone(),
                )
                .await
                .is_ok();
            if !noted {
                continue;
            }
            match self.pick_up_one(actor, &node.id, true).await {
                Ok(started) => done.started.push(started),
                Err(err) => done.failed.push(PickUpFailure {
                    id: node.id.clone(),
                    error: err.message,
                }),
            }
        }
        Ok(done)
    }
}

pub(crate) struct Carry {
    messages: Option<Arc<messages::Messages>>,
    entries: Vec<(u32, String)>,
}

impl Carry {
    pub(crate) fn moved(&self, node: &RailNode, details: &str) {
        let Some(messages) = &self.messages else {
            return;
        };
        let ids: Vec<u32> = self
            .entries
            .iter()
            .filter(|(_, entry)| details.contains(entry.as_str()))
            .map(|(id, _)| *id)
            .collect();
        if let Err(err) = messages.carry(&ids, &node.name) {
            log::warn!(
                "rupd: carried Messages of the replacement {}: {err}",
                node.id
            );
        }
    }
}

pub(crate) fn with_unread(
    messages: Option<&Arc<messages::Messages>>,
    id: &str,
    mut note: String,
) -> (String, Carry) {
    let Some(messages) = messages else {
        return (
            note,
            Carry {
                messages: None,
                entries: Vec::new(),
            },
        );
    };
    let mut carry = Carry {
        messages: Some(Arc::clone(messages)),
        entries: Vec::new(),
    };
    let unread = messages.unread_by(id).unwrap_or_default();
    let unread_ids: std::collections::HashSet<u32> = unread.iter().map(|m| m.id).collect();
    let mut entries = String::new();
    for message in unread {
        let entry = format!(
            "\n- {:?} {} ({:?}): {}",
            message.from.kind, message.from.id, message.kind, message.body
        );
        entries.push_str(&entry);
        carry.entries.push((message.id, entry));
    }
    if !entries.is_empty() {
        entries.insert_str(0, agents::UNREAD_HEADING);
    }
    let marker = agents::note_cut(&format!("note-{id}"));
    let history = messages.history().unwrap_or_default();
    let fit = note
        .len()
        .min(agents::NOTE_MAX.saturating_sub(entries.len() + marker.len()));
    let tail = earlier_questions(&history, id, &unread_ids, entries.len() + fit);
    let budget = agents::NOTE_MAX.saturating_sub(entries.len() + tail.len());
    if note.len() > budget && (!entries.is_empty() || !tail.is_empty()) {
        let mut keep = budget.saturating_sub(marker.len());
        while !note.is_char_boundary(keep) {
            keep -= 1;
        }
        note.truncate(keep);
        note.push_str(&marker);
    }
    note.push_str(&entries);
    note.push_str(&tail);
    (note, carry)
}

fn earlier_questions(
    history: &[contracts::message::Message],
    id: &str,
    unread: &std::collections::HashSet<u32>,
    used: usize,
) -> String {
    use contracts::message::MessageKind;
    const HEADING: &str = agents::QUESTIONS_HEADING;
    let entries: Vec<String> = history
        .iter()
        .filter(|q| q.from.id == id && q.kind == MessageKind::Question && q.reply_to.is_none())
        .map(|q| {
            let mut entry = format!("\n- asked {}: {}", q.to, q.body);
            for reply in history
                .iter()
                .filter(|r| r.reply_to == Some(q.id) && !unread.contains(&r.id))
            {
                entry.push_str(&format!(
                    "\n  - {:?} {} replied: {}",
                    reply.from.kind, reply.from.id, reply.body
                ));
            }
            entry
        })
        .collect();
    if entries.is_empty() {
        return String::new();
    }
    let omitted = format!("\n- (older questions are left out; Pad `note-{id}` is the note)");
    let Some(mut room) = agents::NOTE_MAX.checked_sub(used + HEADING.len() + omitted.len()) else {
        return format!("{HEADING}{omitted}");
    };
    let mut kept = 0;
    for entry in entries.iter().rev() {
        if entry.len() > room {
            break;
        }
        room -= entry.len();
        kept += 1;
    }
    let mut text = String::from(HEADING);
    if kept < entries.len() {
        text.push_str(&omitted);
    }
    for entry in entries.iter().skip(entries.len() - kept) {
        text.push_str(entry);
    }
    text
}
