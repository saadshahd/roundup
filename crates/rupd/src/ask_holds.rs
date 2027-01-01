use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;
use std::sync::{Arc, OnceLock};

use agents::ask_holder::{Addressee, Ask, Hold, Reach, holders};
use contracts::agent::{NodeKind, RailNode};
use contracts::message::{Message, MessageKind};
use contracts::{Actor, ActorKind, EventData, Kind, Weight};
use tokio::sync::broadcast::error::RecvError;
use tokio::sync::{mpsc, oneshot};

#[derive(Default)]
pub(crate) struct Fold {
    log: Vec<Message>,
}

impl Fold {
    pub(crate) fn engaged(&self) -> bool {
        !self.log.is_empty()
    }

    pub(crate) fn apply(&mut self, data: &EventData) -> bool {
        match data {
            EventData::MessageSent(message)
                if message.from.kind == ActorKind::Agent && message.to != Actor::user().id =>
            {
                self.log.push((**message).clone());
                true
            }
            EventData::MessageDropped(message) => {
                self.log.retain(|kept| kept.id != message.id);
                true
            }
            _ => false,
        }
    }

    pub(crate) fn open(&self) -> &[Message] {
        &self.log
    }

    pub(crate) fn holds(
        &mut self,
        nodes: &[RailNode],
        ended: &BTreeSet<u32>,
    ) -> BTreeMap<String, Hold> {
        let resolve = |wire: &str| {
            nodes
                .iter()
                .find(|node| node.id == wire || node.name == wire)
                .map(|node| node.id.clone())
        };
        let mut open: Vec<Message> = Vec::new();
        for message in std::mem::take(&mut self.log) {
            let (from, to) = (resolve(&message.from.id), resolve(&message.to));
            open.retain(|ask| {
                resolve(&ask.from.id) != to || resolve(&ask.to) != from || from.is_none()
            });
            if message.kind == MessageKind::Question {
                open.push(message);
            }
        }
        self.log = open;
        let live: Vec<Message> = self
            .log
            .iter()
            .filter(|message| !ended.contains(&message.id))
            .cloned()
            .collect();
        decide(nodes, &live)
    }
}

fn decide(nodes: &[RailNode], open: &[Message]) -> BTreeMap<String, Hold> {
    let by_wire = |wire: &str| {
        nodes
            .iter()
            .find(|node| node.id == wire || node.name == wire)
    };
    let mut asks = Vec::new();
    let mut messaging = BTreeSet::new();
    let mut addressed = BTreeSet::new();
    for message in open {
        let Some(from) = by_wire(&message.from.id) else {
            continue;
        };
        let to = by_wire(&message.to);
        messaging.insert(from.id.clone());
        addressed.extend(to.map(|node| node.id.clone()));
        asks.push(Ask {
            asker: from.id.clone(),
            to: Addressee::Agent(to.map_or(message.to.clone(), |node| node.name.clone())),
            relays: None,
        });
    }
    let mut relayers: Vec<(String, String)> = Vec::new();
    let mut user_asks = Vec::new();
    for node in nodes.iter().filter(|node| node.is_agent()) {
        let Some(status) = node.status() else {
            continue;
        };
        let dialog = status
            .waiting
            .as_ref()
            .is_some_and(|waiting| waiting.weight == Weight::Quick);
        if status.kind != Kind::NeedsYou || messaging.contains(&node.id) && !dialog {
            continue;
        }
        user_asks.push(node.id.clone());
        if let Some(parent) = node.parent.as_ref().filter(|p| !addressed.contains(*p)) {
            relayers.push((parent.clone(), node.id.clone()));
        }
    }
    for id in &user_asks {
        if !relayers.iter().any(|(parent, _)| parent == id) {
            asks.push(Ask {
                asker: id.clone(),
                to: Addressee::User,
                relays: None,
            });
        }
    }
    for (parent, child) in &relayers {
        asks.push(Ask {
            asker: parent.clone(),
            to: Addressee::User,
            relays: Some(child.clone()),
        });
    }
    let mut holds = holders(&asks, |name| match by_wire(name) {
        Some(node)
            if node.kind() == NodeKind::Workstream
                && !node.asleep()
                && (!node.is_agent() || node.terminal_id().is_none() || messages::ended(node)) =>
        {
            Reach::Stopped("Door".into())
        }
        Some(node) if node.is_agent() => Reach::Reachable,
        _ => Reach::Unreachable("gone".into()),
    });
    for (parent, _) in relayers {
        holds.entry(parent).or_insert(Hold::Relays);
    }
    holds
}

#[derive(Default)]
pub(crate) struct Relist(OnceLock<mpsc::UnboundedSender<oneshot::Sender<Infallible>>>);

impl Relist {
    pub(crate) fn requests(&self) -> mpsc::UnboundedReceiver<oneshot::Sender<Infallible>> {
        let (sender, requests) = mpsc::unbounded_channel();
        let _first_listener_stays = self.0.set(sender);
        requests
    }

    pub(crate) async fn listed(&self) {
        let (done, listed) = oneshot::channel();
        if self.0.get().is_some_and(|keeper| keeper.send(done).is_ok()) {
            let _dropped_when_listed = listed.await;
        }
    }
}

pub(crate) async fn keep(
    mut events: rpc::Live,
    agents: Arc<agents::Agents>,
    reader: crate::digest::Reader,
    sender: Arc<std::sync::OnceLock<Arc<messages::Messages>>>,
    mut requests: mpsc::UnboundedReceiver<oneshot::Sender<Infallible>>,
    first_turn: mpsc::Sender<Infallible>,
) {
    let mut fold = Fold::default();
    let mut applied: BTreeSet<String> = BTreeSet::new();
    let mut listed: BTreeSet<String> = BTreeSet::new();
    let mut first_turn = Some(first_turn);
    loop {
        let mut answered = Vec::new();
        let until_turn_ends = first_turn.take();
        let received = match until_turn_ends {
            Some(_) => None,
            None => tokio::select! {
                received = events.recv() => Some(received),
                Some(done) = requests.recv() => {
                    answered.push(done);
                    None
                }
            },
        };
        let messages = sender.get();
        let waiting = !listed.is_empty()
            || messages.is_some_and(|m| m.wakes().is_ok_and(|wakes| !wakes.is_empty()));
        let due = match received {
            None => true,
            Some(Ok(event)) => match &event.data {
                EventData::AgentStatus(status) => {
                    waiting
                        || fold.engaged()
                        || !applied.is_empty()
                        || status.status.kind == Kind::NeedsYou
                }
                EventData::RailChanged => waiting || fold.engaged() || !applied.is_empty(),
                data => fold.apply(data) || waiting && matches!(data, EventData::MessageSent(_)),
            },
            Some(Err(RecvError::Lagged(_))) => true,
            Some(Err(RecvError::Closed)) => return,
        };
        if !due {
            continue;
        }
        while let Ok(done) = requests.try_recv() {
            answered.push(done);
        }
        let Ok(nodes) = reader.rail().await else {
            continue;
        };
        let messages = sender.get();
        let ended: BTreeSet<u32> = messages
            .and_then(|m| m.ended_asks().ok())
            .unwrap_or_default()
            .into_iter()
            .collect();
        let mut holds = fold.holds(&nodes, &ended);
        let wakes = messages.and_then(|m| m.wakes().ok()).unwrap_or_default();
        let mut waits = crate::wait_end::wake_waits(&nodes, &wakes);
        for (waiter, list) in &waits {
            if let Some(first) = list.first() {
                holds
                    .entry(waiter.clone())
                    .or_insert_with(|| Hold::Blocked(format!("waits on {}", first.name)));
            }
        }
        for (asker, list) in crate::wait_end::ask_waits(&nodes, fold.open(), &ended) {
            waits.entry(asker).or_default().extend(list);
        }
        let mut next: std::collections::HashMap<String, Vec<contracts::agent::Wait>> =
            listed.iter().map(|id| (id.clone(), Vec::new())).collect();
        next.extend(waits);
        listed = next
            .iter()
            .filter(|(_, list)| !list.is_empty())
            .map(|(id, _)| id.clone())
            .collect();
        agents.set_listed_waits(next).await;
        for stale in applied.iter().filter(|id| !holds.contains_key(*id)) {
            agents.set_ask_hold(stale, None);
        }
        for (id, hold) in &holds {
            agents.set_ask_hold(id, Some(hold.clone()));
        }
        applied = holds.keys().cloned().collect();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use contracts::agent::{AgentNode, DoorFacts, NodeBase, Ordinal, Role, WorkstreamNode};
    use contracts::message::MessageStatus;
    use contracts::{Status, WaitingRecord};

    fn status(kind: Kind, weight: Option<Weight>) -> Status {
        Status {
            kind,
            label: "x".into(),
            since: 0,
            finished: "0".into(),
            waiting: weight.map(|weight| {
                Box::new(WaitingRecord {
                    weight,
                    stop: false,
                    ask: None,
                    keys: None,
                    was_doing: None,
                })
            }),
        }
    }

    fn agent(id: &str, parent: Option<&str>, kind: Kind, weight: Option<Weight>) -> RailNode {
        let door = DoorFacts {
            status: Some(status(kind, weight)),
            attempt: Some(Ordinal::first()),
            ..Default::default()
        };
        RailNode {
            base: NodeBase {
                id: id.into(),
                name: id.into(),
                parent: parent.map(str::to_owned),
                ..Default::default()
            },
            role: Role::Agent(AgentNode {
                door,
                ..Default::default()
            }),
        }
    }

    fn door(stopped: bool, kind: Kind) -> RailNode {
        let door = DoorFacts {
            status: Some(status(
                kind,
                (kind == Kind::NeedsYou).then_some(Weight::Deep),
            )),
            attempt: (!stopped).then(Ordinal::first),
            status_revision: Some(Ordinal::first()),
            terminal_id: (!stopped).then(|| "t-door".into()),
            ..Default::default()
        };
        RailNode {
            base: NodeBase {
                id: "door".into(),
                name: "door".into(),
                ..Default::default()
            },
            role: Role::Workstream(WorkstreamNode {
                door,
                ..Default::default()
            }),
        }
    }

    fn question(id: u32, from: &str, to: &str) -> Message {
        Message {
            id,
            from: Actor {
                kind: ActorKind::Agent,
                id: from.into(),
                parent: None,
            },
            to: to.into(),
            kind: MessageKind::Question,
            body: "?".into(),
            reply_to: None,
            status: MessageStatus::Delivered,
            reason: None,
            waiting: None,
            resent: false,
            at: 0,
        }
    }

    #[test]
    fn oap2a_a_question_sent_to_the_user_holds_nobody() {
        let mut fold = Fold::default();
        assert!(!fold.apply(&EventData::MessageSent(question(1, "c", "you").into())));

        let holds = fold.holds(&[agent("c", None, Kind::Idle, None)], &BTreeSet::new());

        assert_eq!(holds, BTreeMap::new());
    }

    #[test]
    fn oap4_replayed_door_and_child_histories_give_one_entry_per_ask() {
        let histories: BTreeMap<String, Vec<String>> = serde_json::from_str(include_str!(
            "../tests/fixtures/oap4_door_and_child_histories.json"
        ))
        .unwrap();
        assert!(!histories.is_empty());
        for (name, steps) in histories {
            let mut fold = Fold::default();
            let (mut stopped, mut open, mut id) = (false, false, 0);
            for step in &steps {
                match step.as_str() {
                    "door stopped" => stopped = true,
                    "door running" => stopped = false,
                    "ask c>door" => {
                        id += 1;
                        open = true;
                        fold.apply(&EventData::MessageSent(Box::new(question(id, "c", "door"))));
                    }
                    "note door>c" => {
                        id += 1;
                        open = false;
                        let mut note = question(id, "door", "c");
                        note.kind = MessageKind::Note;
                        fold.apply(&EventData::MessageSent(Box::new(note)));
                    }
                    other => panic!("{name}: unknown step {other}"),
                }
                let (door_kind, child_kind, weight) = match (open, stopped) {
                    (true, false) => (Kind::NeedsYou, Kind::NeedsYou, Some(Weight::Deep)),
                    (true, true) => (Kind::Idle, Kind::Idle, None),
                    (false, _) => (Kind::Idle, Kind::Idle, None),
                };
                let placed = fold.holds(
                    &[
                        door(stopped, door_kind),
                        agent("c", Some("door"), child_kind, weight),
                    ],
                    &BTreeSet::new(),
                );
                let holders = placed
                    .values()
                    .filter(|hold| matches!(hold, Hold::NeedsYou(_)))
                    .count();
                assert_eq!(
                    holders,
                    usize::from(open),
                    "{name} after {step}: {placed:?}"
                );
            }
        }
    }
}
