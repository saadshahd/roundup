use crate::*;
use contracts::agent::{HandoffParams, NodeKind, PickUpFailure, PickUpResult, PickedUp, RailNode};

pub(crate) struct Pending {
    caller: String,
    builder: String,
    mode: bool,
}

impl Daemon {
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
        self.handoffs.lock().push(Pending {
            caller: actor.id.clone(),
            builder: builder.id.clone(),
            mode,
        });
        Ok(builder)
    }

    async fn settled_answers(&self, id: &str) -> Vec<String> {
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
        messages
            .questions_from(id)
            .unwrap_or_default()
            .iter()
            .filter(|q| q.to == Actor::user().id || doors.contains(&q.to))
            .map(|q| {
                let mut entry = format!("\n- asked {}: {}", q.to, q.body);
                let replies: Vec<_> = messages
                    .replies_to(q.id)
                    .unwrap_or_default()
                    .into_iter()
                    .filter(|r| r.from.kind == ActorKind::User || r.from.id == q.to)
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
    pub(crate) async fn pick_up(
        &self,
        actor: &Actor,
        p: contracts::agent::PickUpParams,
    ) -> Result<PickUpResult, RpcError> {
        match (p.id, p.scope) {
            (Some(id), None) => {
                let door = p.engine.is_some() && self.is_door(&id).await?;
                if door {
                    let start = agents_door(&id, p.engine);
                    return self
                        .start_door(actor, start)
                        .await
                        .map(|node| PickUpResult::One(Box::new(node)));
                }
                self.pick_up_one(actor, &id, false, p.engine.as_deref())
                    .await
                    .map(|node| PickUpResult::One(Box::new(node)))
            }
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

    async fn is_door(&self, id: &str) -> Result<bool, RpcError> {
        Ok(self
            .rail()
            .await?
            .iter()
            .any(|node| node.id == id && node.kind() == contracts::agent::NodeKind::Workstream))
    }

    pub(crate) async fn start_door(
        &self,
        actor: &Actor,
        start: contracts::agent::StartDoorParams,
    ) -> Result<RailNode, RpcError> {
        let id = start.id.clone();
        let node = self.start_door_unqueued(actor, start).await?;
        if self.agents.queue_remove(&id).await? {
            self.queuer().changed();
        }
        Ok(node)
    }

    async fn start_door_unqueued(
        &self,
        actor: &Actor,
        start: contracts::agent::StartDoorParams,
    ) -> Result<RailNode, RpcError> {
        let ctx = self.ctx(actor.clone());
        let switches = start.prompt.is_none()
            && self
                .agents
                .door_switches(&start.id, start.engine.as_deref())
                .await?;
        if !switches {
            return self.agents.start_door_node(&ctx, start).await;
        }
        let prompt = self.switch_prompt(actor, &start.id).await?;
        self.agents
            .stop_before_restart(actor.clone(), &start.id, start.engine.as_deref())
            .await?;
        self.agents.start_switched_door(&ctx, start, prompt).await
    }

    async fn switch_prompt(&self, actor: &Actor, id: &str) -> Result<Option<String>, RpcError> {
        let pad = format!("note-{id}");
        let read: Result<contracts::pad::Pad, RpcError> = self
            .reader()
            .call("pad", "pad.read", json!({"name": pad}), actor.clone())
            .await;
        let door = self
            .rail()
            .await?
            .into_iter()
            .find(|node| node.id == id)
            .ok_or_else(|| RpcError::not_found(format!("{id} is not on the Rail")))?;
        if !door.has_conversation() {
            return Ok(None);
        }
        let note = match read {
            Err(err) if err.code == rpc::code::NOT_FOUND => self
                .brief_from_state(actor, id, &door, false)
                .await?
                .map(|(brief, _)| brief),
            read => Some(read?.text),
        };
        Ok(note.map(|note| agents::switch_prompt(&pad, &door.name, &note)))
    }

    async fn pick_up_one(
        &self,
        actor: &Actor,
        id: &str,
        briefing: bool,
        engine: Option<&str>,
    ) -> Result<RailNode, RpcError> {
        let predecessor = self.agents.pickable(id, engine.is_some()).await?;
        let pad = format!("note-{id}");
        let read: Result<contracts::pad::Pad, RpcError> = self
            .reader()
            .call("pad", "pad.read", json!({"name": pad}), actor.clone())
            .await;
        let order = self.agents.order_of_successor(id).await?;
        let pickup = match read {
            Err(err) if err.code == rpc::code::NOT_FOUND => {
                self.brief_from_state(actor, id, &predecessor, true).await?
            }
            read => Some(with_unread(
                self.sender.get(),
                id,
                order.as_deref(),
                read?.text,
            )),
        };
        let (text, carry) = pickup.unzip();
        if engine.is_some() {
            self.agents
                .stop_before_restart(actor.clone(), id, engine)
                .await?;
        }
        let moved = |node: &RailNode, details: &str| {
            if let Some(carry) = &carry {
                carry.moved(node, details);
            }
        };
        self.agents
            .start_pickup(
                &self.ctx(actor.clone()),
                id,
                &pad,
                text.as_deref(),
                briefing,
                engine,
                Some(&moved),
            )
            .await
    }

    async fn brief_from_state(
        &self,
        actor: &Actor,
        id: &str,
        predecessor: &RailNode,
        unread: bool,
    ) -> Result<Option<(String, Carry)>, RpcError> {
        let rail = self.rail().await?;
        let home = crate::rail_index::RailIndex::new(&rail)
            .workstream_of(id)
            .map(|node| node.id.clone());
        let reader = self.reader();
        let todos: Vec<contracts::todo::TodoRow> = reader
            .call(
                "todo",
                "todo.list",
                json!({"done": false, "limit": 500}),
                actor.clone(),
            )
            .await?;
        let rows: Vec<contracts::pad::PadRow> = reader
            .call("pad", "pad.list", json!({}), actor.clone())
            .await?;
        let place = |at: &Option<String>| match at {
            Some(at) => rail
                .iter()
                .find(|node| &node.id == at)
                .map_or_else(|| at.clone(), |node| format!("in {}", node.name)),
            None => "in the Project".to_owned(),
        };
        let pads: Vec<(String, String)> = rows
            .iter()
            .filter(|row| {
                (row.creator.kind == ActorKind::Agent && row.creator.id == id)
                    || (home.is_some() && row.home == home)
            })
            .map(|row| (row.name.clone(), place(&row.home)))
            .collect();
        let todos: Vec<(u32, String)> = todos
            .into_iter()
            .filter(|todo| {
                todo.owner
                    .as_ref()
                    .is_some_and(|owner| owner.kind == ActorKind::Agent && owner.id == id)
            })
            .map(|todo| (todo.id, todo.title))
            .collect();
        let changed = self.agents.diff_stat(id).await;
        let given = self.agents.order_of_successor(id).await?;
        let (mut unread_lines, carry) = unread_entries(self.sender.get(), id, given.as_deref());
        unread_lines.retain(|(_, line)| unread && !line.is_empty());
        let order = predecessor.work();
        let ordered = matches!(order, Some(contracts::agent::Order::Work { .. }));
        let more =
            !(todos.is_empty() && pads.is_empty() && unread_lines.is_empty()) || changed.is_some();
        if !(more || ordered && predecessor.has_conversation()) {
            return Ok(None);
        }
        let text = agents::brief_text(&agents::Brief {
            order: order.as_ref(),
            todos: &todos,
            pads: &pads,
            changed: changed.as_deref(),
            unread: &unread_lines,
        });
        Ok(Some((text, carry)))
    }

    async fn pick_up_scope(&self, actor: &Actor, scope: &str) -> Result<PickedUp, RpcError> {
        let rail = self.rail().await?;
        let starts = crate::acts::Acts::new(self)
            .starts(actor, &rail, scope)
            .await;
        let mut done = PickedUp {
            started: Vec::new(),
            failed: Vec::new(),
        };
        for id in starts {
            match self.pick_up_one(actor, &id, true, None).await {
                Ok(started) => done.started.push(started),
                Err(err) => done.failed.push(PickUpFailure {
                    id,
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

fn unread_entries(
    messages: Option<&Arc<messages::Messages>>,
    id: &str,
    order: Option<&str>,
) -> (Vec<(u32, String)>, Carry) {
    let Some(messages) = messages else {
        return (
            Vec::new(),
            Carry {
                messages: None,
                entries: Vec::new(),
            },
        );
    };
    let entries: Vec<(u32, String)> = messages
        .unread_by(id)
        .unwrap_or_default()
        .into_iter()
        .map(|message| {
            if is_first_order(&message, order) {
                return (message.id, String::new());
            }
            let entry = format!(
                "- {:?} {} ({:?}): {}",
                message.from.kind, message.from.id, message.kind, message.body
            );
            (message.id, entry)
        })
        .collect();
    let carry = Carry {
        messages: Some(Arc::clone(messages)),
        entries: entries.clone(),
    };
    (entries, carry)
}

fn is_first_order(message: &contracts::message::Message, order: Option<&str>) -> bool {
    message.from == Actor::daemon() && order.is_some_and(|order| message.body.starts_with(order))
}

pub(crate) fn with_unread(
    messages: Option<&Arc<messages::Messages>>,
    id: &str,
    order: Option<&str>,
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
        if is_first_order(&message, order) {
            carry.entries.push((message.id, String::new()));
            continue;
        }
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
    let fit = note
        .len()
        .min(agents::NOTE_MAX.saturating_sub(entries.len() + marker.len()));
    let tail = earlier_questions(messages, id, &unread_ids, entries.len() + fit);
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
    messages: &messages::Messages,
    id: &str,
    unread: &std::collections::HashSet<u32>,
    used: usize,
) -> String {
    const HEADING: &str = agents::QUESTIONS_HEADING;
    let entries: Vec<String> = messages
        .questions_from(id)
        .unwrap_or_default()
        .iter()
        .map(|q| {
            let mut entry = format!("\n- asked {}: {}", q.to, q.body);
            for reply in messages
                .replies_to(q.id)
                .unwrap_or_default()
                .iter()
                .filter(|r| !unread.contains(&r.id))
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

fn agents_door(id: &str, engine: Option<String>) -> contracts::agent::StartDoorParams {
    contracts::agent::StartDoorParams {
        prompt: None,
        cols: None,
        rows: None,
        permission_mode: None,
        engine,
        id: id.to_owned(),
        model: None,
        effort: None,
    }
}
