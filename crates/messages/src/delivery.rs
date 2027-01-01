#![deny(clippy::struct_excessive_bools)]

use super::*;

const RESYNC_RETRY: std::time::Duration =
    std::time::Duration::from_millis(failure::READ_RETRY_MS as u64);

pub(super) fn start_listener(inner: &Arc<Inner>) {
    inner.listener_started.call_once(|| {
        crate::clock::spawn_push_clock(Arc::downgrade(inner), Arc::clone(&inner.work));
        if let Some(events) = lock(&inner.events).take() {
            spawn_status_listener(Arc::clone(inner), events);
        }
    });
}

fn spawn_status_listener(inner: Arc<Inner>, mut events: rpc::Live) {
    tokio::spawn(async move {
        let mut resync_due = !resync(&inner).await;
        #[cfg(test)]
        let _ = inner.completed.send("initial");
        loop {
            let event = tokio::select! {
                event = events.recv() => event,
                () = tokio::time::sleep(RESYNC_RETRY), if resync_due => {
                    resync_due = !resync(&inner).await;
                    continue;
                }
            };
            match failure::saw(&inner, event) {
                Ok(contracts::Event {
                    data: EventData::AgentStatus(status),
                    ..
                }) => {
                    let applied = guarded(
                        "on_status",
                        on_status_labeled(
                            &inner,
                            &status.id,
                            &status.attempt,
                            &status.status_revision,
                            status.status.kind,
                            &status.status.label,
                            status.status.since,
                        ),
                    )
                    .await;
                    resync_due |= !matches!(applied, Ok(true));
                    #[cfg(test)]
                    let _ = inner.completed.send("on_status");
                }
                Ok(contracts::Event {
                    data: EventData::AgentChannel(channel),
                    ..
                }) => {
                    if channel.channel != contracts::agent::Channel::Pending {
                        deliver_pending(&inner, &channel.id).await;
                    }
                    #[cfg(test)]
                    let _ = inner.completed.send("on_channel");
                }
                Ok(contracts::Event {
                    data: EventData::MessageDelivered(reply),
                    ..
                }) => {
                    crate::pushes::drop_answered(&inner, &reply).await;
                    #[cfg(test)]
                    let _ = inner.completed.send("on_delivered");
                }
                Ok(contracts::Event {
                    data: EventData::RailRenamed { id, name },
                    ..
                }) => {
                    if let Err(err) = lock(&inner.store).record_sender_name(&id, &name) {
                        log_failure("rename", &err.to_string());
                    }
                    #[cfg(test)]
                    let _ = inner.completed.send("rename");
                }
                Ok(contracts::Event {
                    data: EventData::RailChanged,
                    ..
                }) => resync_due = true,
                Ok(_) => {}
                Err(RecvError::Lagged(_)) => resync_due = true,
                Err(RecvError::Closed) => break,
            }
            if resync_due {
                resync_due = !resync(&inner).await;
            }
        }
    });
}

#[cfg(test)]
pub(super) async fn on_status(
    inner: &Arc<Inner>,
    agent: &str,
    attempt: &str,
    revision: &str,
    kind: Kind,
) {
    let (attempt, revision) = (
        contracts::agent::Ordinal::parse(attempt).expect("test Attempt"),
        contracts::agent::Ordinal::parse(revision).expect("test Status revision"),
    );
    on_status_labeled(inner, agent, &attempt, &revision, kind, "", 0).await;
}

pub(super) async fn on_status_labeled(
    inner: &Arc<Inner>,
    agent: &str,
    attempt: &contracts::agent::Ordinal,
    revision: &contracts::agent::Ordinal,
    kind: Kind,
    label: &str,
    since: i64,
) -> bool {
    let applied = apply_status(inner, agent, attempt, revision, kind, label, since).await;
    if let Err(err) = &applied {
        log_failure("on_status", &err.to_string());
    }
    applied.is_ok()
}

async fn apply_status(
    inner: &Arc<Inner>,
    agent: &str,
    attempt: &contracts::agent::Ordinal,
    revision: &contracts::agent::Ordinal,
    kind: Kind,
    label: &str,
    since: i64,
) -> Result<(), Error> {
    let at = (attempt.get(), revision.get());
    if kind == Kind::Working {
        let received = failure::late_receipt(inner, agent, at);
        if !received.is_empty() {
            confirm_ids(inner, agent, &received);
        }
        lock(&inner.kept_back).turn_started(agent);
        crate::pushes::release_quiet(inner, agent, true).await;
    }
    let new_attempt = lock(&inner.store)
        .generation(agent)?
        .is_none_or(|state| state.attempt < at.0);
    let retained = if new_attempt || matches!(kind, Kind::Done | Kind::Error) {
        let Ok(nodes) = load_rail_nodes(inner).await else {
            return Ok(());
        };
        nodes
            .iter()
            .any(|node| node.id == agent && node.kind() == contracts::agent::NodeKind::Workstream)
    } else {
        false
    };
    let (closed, ready) = if kind == Kind::Error {
        let Ok(nodes) = load_rail_nodes(inner).await else {
            return Ok(());
        };
        let node = nodes
            .iter()
            .find(|node| node.id == agent && binding(node).0 == at.0);
        (
            node.is_none_or(ended),
            node.is_some_and(|node| {
                binding(node) == at && node.status().is_some_and(|s| s.kind == Kind::Error)
            }),
        )
    } else {
        (false, ready(kind, label))
    };
    {
        let mut store = lock(&inner.store);
        (inner.fault)("on_status")?;
        reconcile(
            inner,
            &mut store,
            agent,
            at,
            Ending {
                end: if closed {
                    End::Closed
                } else if label == agents::ASLEEP {
                    End::Asleep
                } else {
                    End::Live
                },
                receiver: receiver_of(retained),
                restart: false,
            },
        )?;
    }
    let rest = (at.0, since);
    let overlaid = kind == Kind::Blocked && lock(&inner.rested).get(agent) == Some(&rest);
    if !closed && ready && !overlaid {
        lock(&inner.rested).insert(agent.to_owned(), rest);
        on_idle(inner, agent, at, Pick::Next).await?;
    }
    Ok(())
}

async fn on_idle(
    inner: &Arc<Inner>,
    agent: &str,
    at: store::Binding,
    pick: Pick,
) -> Result<(), Error> {
    let now = (inner.clock)();
    lock(&inner.kept_back).turn_ended(agent, now);
    crate::pushes::release_quiet(inner, agent, false).await;
    crate::pushes::catch_up(inner, agent).await;
    let _delivery = inner.delivery.write().await;
    let typed_only = match inner.inbox.get() {
        Some(inbox) => !inbox.has_inbox(agent).await,
        None => false,
    };
    if typed_only {
        return crate::note_inbox::deliver_typed(inner, agent, at, pick).await;
    }
    let state = match inner.inbox.get() {
        Some(inbox) => inbox.check(agent).await,
        None => contracts::agent::Inbox::Missing,
    };
    let found = {
        let store = lock(&inner.store);
        let reserved = store.is_reserved(agent)?;
        if matches!(
            step::retirement_event(
                store.retirement(agent)?.is_some(),
                step::restart_event(reserved, Event::Idle)
            ),
            Event::Busy
        ) || store.require_generation(agent, at).is_err()
        {
            if reserved {
                let ids: Vec<u32> = store.list_pending_to(agent)?.iter().map(|m| m.id).collect();
                failure::hold(inner, &ids, Some(failure::RESTART_RESERVED));
            }
            return Ok(());
        }
        let upto = (at.0, at.1.saturating_add(i64::from(pick == Pick::Fresh)));
        let typing = lock(&inner.typing);
        let mut pending = store.pending_queue(agent, upto)?;
        pending.retain(|m| !typing.contains(&m.id));
        drop(typing);
        let ids = idle_batch(&pending);
        pending.retain(|m| ids.contains(&m.id));
        pending
    };
    if !found.is_empty() {
        inbox::send(inner, agent, at, pick, found, state).await?;
    }
    Ok(())
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Pick {
    Next,
    Fresh,
}

pub(super) async fn deliver_pending(inner: &Arc<Inner>, agent: &str) {
    if let Err(err) = try_deliver_pending(inner, agent).await {
        log_failure("deliver_pending", &err.to_string());
    }
}

async fn try_deliver_pending(inner: &Arc<Inner>, agent: &str) -> Result<(), Error> {
    let Ok(nodes) = load_rail_nodes(inner).await else {
        return Ok(());
    };
    if let Some(node) = nodes
        .iter()
        .find(|node| node.id == agent && takes_now(node))
    {
        on_idle(inner, agent, binding(node), Pick::Fresh).await?;
    } else if let Some(node) = nodes.iter().find(|node| {
        node.id == agent && !ended(node) && !node.asleep() && node.status_revision().is_some()
    }) {
        let pending = lock(&inner.store).list_pending_to(&node.id)?;
        let fresh: Vec<u32> = {
            let waiting = lock(&inner.waiting);
            pending
                .iter()
                .map(|m| m.id)
                .filter(|id| !waiting.contains_key(id))
                .collect()
        };
        failure::hold(inner, &fresh, Some(failure::busy_reason(node.status())));
    }
    Ok(())
}

fn stop_recorded(kind: Kind, label: &str) -> bool {
    kind == Kind::Working && label.starts_with("waiting on ")
}

fn stalled(kind: Kind, label: &str) -> bool {
    kind == Kind::Working && label == agents::STALLED
}

fn at_prompt(kind: Kind, label: &str) -> bool {
    stop_recorded(kind, label)
        || agents::stop_asks(kind, label)
        || agents::ask_holder::is_unreached_ask(kind, label)
        || stalled(kind, label)
}

fn ready(kind: Kind, label: &str) -> bool {
    label != agents::ASLEEP
        && (matches!(kind, Kind::Idle | Kind::Blocked | Kind::Error) || at_prompt(kind, label))
}

pub(super) fn takes_now(node: &RailNode) -> bool {
    !ended(node)
        && !node.asleep()
        && node.status_revision().is_some()
        && node
            .status()
            .is_some_and(|status| ready(status.kind, &status.label))
}

pub(super) fn binding(node: &RailNode) -> store::Binding {
    (
        node.attempt()
            .as_ref()
            .map_or(0, contracts::agent::Ordinal::get),
        node.status_revision()
            .as_ref()
            .map_or(0, contracts::agent::Ordinal::get),
    )
}

pub fn ended(node: &RailNode) -> bool {
    let Some(door) = node.role.door() else {
        return true;
    };
    if node.asleep() {
        return false;
    }
    let terminal = door.terminal_id.is_some();
    ((door.status_revision.is_none() || door.status.is_none()) && !terminal)
        || door
            .status
            .as_ref()
            .is_some_and(|s| s.kind == Kind::Done || (s.kind == Kind::Error && !terminal))
}

fn finished(node: &RailNode) -> bool {
    node.status().is_some_and(|s| s.kind == Kind::Done)
}

pub fn closes(node: &RailNode) -> bool {
    ended(node) && !finished(node)
}

fn permanently_ended(node: &RailNode) -> bool {
    closes(node) && node.terminal_id().is_none()
}

fn reconcile_node(
    inner: &Inner,
    store: &mut Store,
    node: &RailNode,
    restart: bool,
) -> Result<(), Error> {
    let mut events = Vec::new();
    let result = reconcile_node_into(store, node, restart, &mut events);
    emit_all(inner, events);
    result
}

pub(super) fn reconcile_node_into(
    store: &mut Store,
    node: &RailNode,
    restart: bool,
    events: &mut Vec<EventData>,
) -> Result<(), Error> {
    let at = binding(node);
    let poisoned = store.generation(&node.id)?.is_some_and(|state| {
        state.attempt == at.0
            && state.revision == i64::MAX
            && state.closed_revision == i64::MAX
            && state.closed
    });
    if reopens(node, store.retirement(&node.id)?.is_some())
        && (restart || node.status_revision().is_none() || poisoned)
    {
        store.atomically(|store| {
            for message in store.list_pending_to(&node.id)? {
                if store.bound(message.id)?.0 == at.0 {
                    store.bind(message.id, (at.0, 0))?;
                }
            }
            if restart || poisoned {
                store.set_generation(&node.id, reopened(at))?;
            }
            Ok(())
        })?;
    }
    reconcile_into(store, &node.id, at, ending(node, restart), events)
}

pub(super) fn reopens(node: &RailNode, retiring: bool) -> bool {
    (node.terminal_id().is_some() || node.asleep()) && !ended(node) && !retiring
}

pub(super) fn reopened(at: store::Binding) -> store::ReceiverState {
    store::ReceiverState {
        attempt: at.0,
        revision: at.1,
        closed_revision: -1,
        closed: false,
    }
}

pub(super) fn ending(node: &RailNode, restart: bool) -> Ending {
    Ending {
        end: if permanently_ended(node) {
            End::Gone
        } else if closes(node) {
            End::Closed
        } else if node.asleep() {
            End::Asleep
        } else {
            End::Live
        },
        receiver: receiver_of(node.kind() == contracts::agent::NodeKind::Workstream),
        restart,
    }
}

pub(super) fn reconciled(
    mut state: store::ReceiverState,
    at: store::Binding,
    end: End,
    retiring: bool,
    reserved: bool,
) -> store::ReceiverState {
    state.revision = state.revision.max(at.1);
    if end.closes() {
        state.closed_revision = state.closed_revision.max(at.1);
    }
    state.closed |= retiring || (end == End::Gone && !reserved);
    state
}

pub(super) fn accept_receiver(
    inner: &Inner,
    store: &mut Store,
    node: &RailNode,
) -> Result<(), Error> {
    if store.retirement(&node.id)?.is_some() {
        return Err(Error::conflict("receiver reserved for retirement"));
    }
    reconcile_node(inner, store, node, false)?;
    store.require_generation(&node.id, binding(node))
}

pub(super) fn accept_reservation(
    inner: &Inner,
    store: &mut Store,
    node: &RailNode,
) -> Result<(), Error> {
    let at = binding(node);
    reconcile_node(inner, store, node, false)?;
    if ended(node) {
        if store
            .generation(&node.id)?
            .is_none_or(|state| state.attempt != at.0)
        {
            return Err(Error::conflict("stale receiver Attempt"));
        }
        Ok(())
    } else {
        store.require_generation(&node.id, at)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum End {
    Live,
    Asleep,
    Closed,
    Gone,
}

impl End {
    pub(super) fn closes(self) -> bool {
        matches!(self, Self::Closed | Self::Gone)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum Receiver {
    Door,
    Agent,
}

fn receiver_of(retained: bool) -> Receiver {
    if retained {
        Receiver::Door
    } else {
        Receiver::Agent
    }
}

#[derive(Clone, Copy)]
pub(super) struct Ending {
    pub(super) end: End,
    pub(super) receiver: Receiver,
    pub(super) restart: bool,
}

pub(super) fn reconcile(
    inner: &Inner,
    store: &mut Store,
    agent: &str,
    at: store::Binding,
    end: Ending,
) -> Result<(), Error> {
    let mut events = Vec::new();
    let result = reconcile_into(store, agent, at, end, &mut events);
    emit_all(inner, events);
    result
}

pub(super) fn emit_all(inner: &Inner, events: Vec<EventData>) {
    for event in events {
        inner.bus.emit(Actor::daemon(), event);
    }
}

pub(super) fn reconcile_into(
    store: &mut Store,
    agent: &str,
    at: store::Binding,
    end: Ending,
    events: &mut Vec<EventData>,
) -> Result<(), Error> {
    let Ending {
        end,
        receiver,
        restart,
    } = end;
    let closed = end.closes();
    let retained = receiver == Receiver::Door;
    let previous = store.generation(agent)?;
    let reserved = store.is_reserved(agent)?;
    let retiring = store.retirement(agent)?.is_some();
    let slept = end == End::Asleep
        || (!closed
            && previous.is_some_and(|state| store.slept.get(agent) == Some(&state.attempt)));
    let through = if end == End::Gone {
        Some((at.0, i64::MAX))
    } else if closed {
        Some(at)
    } else if previous.is_none_or(|state| state.attempt < at.0) {
        Some((at.0.saturating_sub(1), i64::MAX))
    } else {
        None
    };
    if let Some(through) = through.filter(|_| {
        !retiring
            && (slept || matches!(step::door_event(retained, Event::ReceiverExit), Event::Busy))
    }) {
        if through.0 < at.0 {
            store.atomically(|store| {
                for message in store.list_pending_to(agent)? {
                    if store.bound(message.id)? <= through {
                        store.bind(message.id, (at.0, 0))?;
                        if store.in_flight(message.id)? {
                            store.resend(message.id)?;
                        }
                    }
                }
                Ok(())
            })?;
        }
    } else if let Some(through) = through.filter(|_| {
        matches!(
            step::retirement_event(retiring, step::restart_event(reserved, Event::ReceiverExit)),
            Event::ReceiverExit
        )
    }) {
        let rebind = (through.0 < at.0).then_some((at.0, 0));
        let keep = Some(rebind);
        let (dropped, notes) = store.atomically(|store| {
            let dropped = store.drop_all_pending(
                agent,
                Reason::ReceiverGone,
                through,
                gone_drops,
                keep,
                restart,
            )?;
            let notes = return_notes(store, agent, &dropped)?;
            Ok((dropped, notes))
        })?;
        for message in dropped {
            events.push(EventData::MessageDropped(message.into()));
        }
        for note in notes {
            events.push(EventData::MessageSent(note.into()));
        }
    }
    if previous.is_some_and(|state| state.attempt > at.0) {
        return Ok(());
    }
    if end == End::Asleep {
        store.slept.insert(agent.to_owned(), at.0);
    }
    let state = previous
        .filter(|state| state.attempt == at.0)
        .unwrap_or_else(|| reopened(at));
    store.set_generation(agent, reconciled(state, at, end, retiring, reserved))
}

const NOTE_IDS: usize = 32;
const NOTE_CAUSE_BYTES: usize = 512;

fn return_note_body(ids: &[u32], name: &str, cause: &str) -> String {
    let list = |ids: &[u32]| {
        ids.iter()
            .map(|id| format!("#{id}"))
            .collect::<Vec<_>>()
            .join(" ")
    };
    let cause = if cause.len() > NOTE_CAUSE_BYTES {
        let end = (0..=NOTE_CAUSE_BYTES)
            .rev()
            .find(|&i| cause.is_char_boundary(i))
            .unwrap_or(0);
        format!("{} [cut]", cause.get(..end).unwrap_or_default())
    } else {
        cause.to_owned()
    };
    let (head, rest) = ids.split_at_checked(NOTE_IDS).unwrap_or((ids, &[]));
    let Some((first, last)) = rest.first().zip(rest.last()) else {
        return format!("[return] {} never reached {name}: {cause}", list(ids));
    };
    format!(
        "[return] {}\n[+{} more: #{first} to #{last}]\nnever reached {name}: {cause}",
        list(head),
        rest.len(),
    )
}

fn return_note_with_move(stayed: &[u32], carried: &[u32], replacement: &str, name: &str) -> String {
    let cause = "it ended before they were read";
    if carried.is_empty() {
        return return_note_body(stayed, name, cause);
    }
    let (head, rest) = carried.split_at_checked(NOTE_IDS).unwrap_or((carried, &[]));
    let mut moved = head
        .iter()
        .map(|id| format!("#{id}"))
        .collect::<Vec<_>>()
        .join(" ");
    if !rest.is_empty() {
        moved.push_str(&format!(" [+{} more]", rest.len()));
    }
    let line = format!("{moved} moved to {}", replacement.replace('\n', " "));
    if stayed.is_empty() {
        return format!("[return] {line}");
    }
    format!("{}\n{line}", return_note_body(stayed, name, cause))
}

fn return_notes(
    store: &mut Store,
    agent: &str,
    dropped: &[Message],
) -> Result<Vec<Message>, Error> {
    let mut senders: Vec<&Actor> = Vec::new();
    for message in dropped {
        if message.from.kind == ActorKind::Agent && !senders.contains(&&message.from) {
            senders.push(&message.from);
        }
    }
    let name = store.sender_name(agent)?;
    let mut notes = Vec::new();
    for sender in senders {
        let mut ids: Vec<u32> = dropped
            .iter()
            .filter(|m| &m.from == sender)
            .map(|m| m.id)
            .collect();
        ids.sort_unstable();
        let (carried, stayed): (Vec<u32>, Vec<u32>) =
            ids.iter().partition(|id| store.moved.contains_key(id));
        let target = carried
            .first()
            .and_then(|id| store.moved.get(id))
            .cloned()
            .unwrap_or_default();
        for id in &carried {
            store.moved.remove(id);
        }
        let body = return_note_with_move(&stayed, &carried, &target, &name);
        let at = dropped.iter().map(|m| m.at).max().unwrap_or(0);
        let binding = store
            .generation(&sender.id)?
            .map_or((0, 0), |state| (state.attempt, state.revision));
        notes.push(store.insert(
            &Actor::daemon(),
            &sender.id,
            MessageKind::Note,
            &body,
            None,
            MessageStatus::Pending,
            None,
            at,
            binding,
            &crate::pushes::Payload::Note,
        )?);
    }
    Ok(notes)
}

impl Messages {
    pub async fn inbox_listening(&self, agent: &str) -> bool {
        match self.inner.inbox.get() {
            Some(inbox) => inbox.check(agent).await != contracts::agent::Inbox::Missing,
            None => false,
        }
    }

    pub(super) async fn resolve_receiver(&self, to: &str) -> Result<Option<RailNode>, Error> {
        if to == Actor::user().id {
            return Ok(None);
        }
        let nodes = load_rail_nodes(&self.inner).await?;
        let node = nodes
            .into_iter()
            .find(|node| node.id == to)
            .ok_or_else(|| Error::not_found(format!("actor {to}")))?;
        Ok(Some(node))
    }
}

#[cfg(test)]
#[path = "delivery_na11545c_tests.rs"]
mod na11545c_tests;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::inbox::tests::{pending, pending_as, setup};
    use contracts::agent::DigestEntry;

    #[tokio::test(start_paused = true)]
    async fn b5640e_quiet_work_rides_one_idle_batch() {
        let dir = tempfile::tempdir().unwrap();
        let (messages, _, inbox) = setup(dir.path());
        let entry = DigestEntry {
            name: "child".into(),
            kind: Kind::Working,
            last: "unchanged".into(),
            todos: 2,
            link: None,
            pads: vec![],
        };
        let body = crate::digest::push_body(&entry);
        let payload = crate::pushes::Payload::Digest {
            entries: vec![entry],
            stands_for: 1,
            as_of: Vec::new(),
        };
        let history = lock(&messages.inner.store)
            .insert(
                &Actor::daemon(),
                "m",
                MessageKind::Note,
                &body,
                None,
                MessageStatus::Delivered,
                None,
                0,
                (1, 1),
                &payload,
            )
            .unwrap();
        let quiet = pending_as(&messages, &Actor::daemon(), &body, &payload);
        on_idle(&messages.inner, "m", (1, 2), Pick::Next)
            .await
            .unwrap();
        assert!(lock(&inbox.batches).is_empty());
        assert!(!lock(&messages.inner.store).in_flight(quiet.id).unwrap());
        let ordinary = pending(&messages, &Actor::user(), "please continue");
        on_idle(&messages.inner, "m", (1, 2), Pick::Next)
            .await
            .unwrap();
        {
            let batches = lock(&inbox.batches);
            assert_eq!(batches.len(), 1);
            assert_eq!(
                batches[0].iter().map(|e| e.0).collect::<Vec<_>>(),
                [quiet.id, ordinary.id]
            );
        }
        for id in [quiet.id, ordinary.id] {
            let store = lock(&messages.inner.store);
            assert!(store.in_flight(id).unwrap());
            assert_eq!(
                store.get(id).unwrap().unwrap().status,
                MessageStatus::Pending
            );
        }
        on_idle(&messages.inner, "m", (1, 2), Pick::Next)
            .await
            .unwrap();
        assert_eq!(lock(&inbox.batches).len(), 1);
        messages.confirm_inbox("m", &[quiet.id, ordinary.id]);
        for id in [history.id, quiet.id, ordinary.id] {
            assert_eq!(
                lock(&messages.inner.store).get(id).unwrap().unwrap().status,
                MessageStatus::Delivered
            );
        }
        on_idle(&messages.inner, "m", (1, 2), Pick::Next)
            .await
            .unwrap();
        assert_eq!(lock(&inbox.batches).len(), 1);
    }

    #[tokio::test(start_paused = true)]
    async fn dtc7a_every_door_turn_start_releases_the_kept_back_note() {
        crate::test_log::log_to_stderr();
        let dir = tempfile::tempdir().unwrap();
        let (messages, _, _) = setup(dir.path());
        let inner = &messages.inner;
        let received = pending(&messages, &Actor::user(), "typed").id;
        for (case, attempt, revision, typed) in [
            ("working after a late receipt", "1", "3", true),
            ("working with nothing received", "1", "4", false),
            ("working in a later attempt", "2", "1", false),
        ] {
            if typed {
                crate::failure::typed_unreceipted(inner, "m", (1, 2), &[received]);
            }
            lock(&inner.kept_back).hold("m", "kid", 0);
            crate::test_log::take();
            on_status(inner, "m", attempt, revision, Kind::Working).await;
            assert_eq!(lock(&inner.kept_back).kept("m"), 1, "{case}");
            on_idle(inner, "m", (1, 2), Pick::Next).await.unwrap();
            assert_eq!(lock(&inner.kept_back).kept("m"), 0, "{case}");
            let lines = crate::test_log::take();
            let released: Vec<_> = lines
                .iter()
                .filter(|l| l.contains("released farewell"))
                .collect();
            assert_eq!(released.len(), 1, "{case}: {lines:?}");
            assert!(released[0].contains("act=none"), "{case}: {released:?}");
            on_idle(inner, "m", (1, 2), Pick::Next).await.unwrap();
            assert!(crate::test_log::take().is_empty(), "{case}");
        }
    }
}

#[cfg(test)]
mod dcl_tests {
    use super::*;
    use crate::inbox::tests::setup;

    #[tokio::test(start_paused = true)]
    async fn dcl4_killed_subagent_returns_pending_messages_once() {
        let dir = tempfile::tempdir().unwrap();
        let (messages, _, _) = setup(dir.path());
        let door = Actor {
            kind: ActorKind::Agent,
            id: "door".into(),
            parent: None,
        };
        let send = |body: &str| {
            lock(&messages.inner.store)
                .insert(
                    &door,
                    "m",
                    MessageKind::Note,
                    body,
                    None,
                    MessageStatus::Pending,
                    None,
                    5,
                    (1, 1),
                    &crate::pushes::Payload::Note,
                )
                .unwrap()
                .id
        };
        let (a, b) = (send("one"), send("two"));
        for _ in 0..2 {
            let mut store = lock(&messages.inner.store);
            reconcile(
                &messages.inner,
                &mut store,
                "m",
                (1, 9),
                Ending {
                    end: End::Gone,
                    receiver: Receiver::Agent,
                    restart: false,
                },
            )
            .unwrap();
            assert!(store.list_pending_to("m").unwrap().is_empty());
        }
        let store = lock(&messages.inner.store);
        for id in [a, b] {
            let m = store.get(id).unwrap().unwrap();
            assert_eq!(m.status, MessageStatus::Dropped);
            assert_eq!(m.reason, Some(Reason::ReceiverGone));
        }
        let notes = store.list_pending_to("door").unwrap();
        assert_eq!(notes.len(), 1);
        assert_eq!(notes[0].from, Actor::daemon());
        assert!(
            notes[0].body.contains(&format!("#{a} #{b} never reached")),
            "{}",
            notes[0].body
        );
    }

    fn kill_with_pending(count: usize) -> (tempfile::TempDir, Messages, Vec<u32>) {
        let dir = tempfile::tempdir().unwrap();
        let (messages, _, _) = setup(dir.path());
        let door = Actor {
            kind: ActorKind::Agent,
            id: "door".into(),
            parent: None,
        };
        let ids: Vec<u32> = (0..count)
            .map(|_| {
                lock(&messages.inner.store)
                    .insert(
                        &door,
                        "m",
                        MessageKind::Note,
                        "x",
                        None,
                        MessageStatus::Pending,
                        None,
                        5,
                        (1, 1),
                        &crate::pushes::Payload::Note,
                    )
                    .unwrap()
                    .id
            })
            .collect();
        for _ in 0..2 {
            let mut store = lock(&messages.inner.store);
            reconcile(
                &messages.inner,
                &mut store,
                "m",
                (1, 9),
                Ending {
                    end: End::Gone,
                    receiver: Receiver::Agent,
                    restart: false,
                },
            )
            .unwrap();
        }
        (dir, messages, ids)
    }

    #[tokio::test(start_paused = true)]
    async fn rn1_a_return_note_lists_32_ids_and_counts_the_rest() {
        let (_dir, messages, ids) = kill_with_pending(40);
        let store = lock(&messages.inner.store);
        for id in &ids {
            assert_eq!(
                store.get(*id).unwrap().unwrap().status,
                MessageStatus::Dropped
            );
        }
        let notes = store.list_pending_to("door").unwrap();
        assert_eq!(notes.len(), 1);
        let lines: Vec<&str> = notes[0].body.lines().collect();
        let listed: Vec<String> = ids[..32].iter().map(|id| format!("#{id}")).collect();
        assert_eq!(lines[0], format!("[return] {}", listed.join(" ")));
        assert_eq!(lines[1], format!("[+8 more: #{} to #{}]", ids[32], ids[39]));
        assert!(lines[2].starts_with("never reached "));
    }

    #[test]
    fn rn2_a_return_note_with_a_long_cause_stays_within_8192_bytes() {
        let ids: Vec<u32> = (1000..1040).collect();
        let body = return_note_body(&ids, "m", &"é".repeat(10_000));
        assert!(body.len() <= 8192, "{}", body.len());
        assert!(body.ends_with("é [cut]"));
        assert!(body.contains("[+8 more: #1032 to #1039]"));
        assert!(body.contains("#1031\n"));
    }
}
