use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use agents::ask_holder::{Addressee, Ask, Hold, Reach, holders};
use contracts::agent::{NodeKind, RailNode};
use contracts::message::{Message, MessageKind};
use contracts::{ActorKind, EventData, Kind, Weight};
use tokio::sync::broadcast::error::RecvError;

use crate::wake::is_agent;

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
            EventData::MessageSent(message) if message.from.kind == ActorKind::Agent => {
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

    pub(crate) fn holds(&mut self, nodes: &[RailNode]) -> BTreeMap<String, Hold> {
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
        decide(nodes, &self.log)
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
    for node in nodes.iter().filter(|node| is_agent(node)) {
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
        Some(node) if is_agent(node) => Reach::Reachable,
        Some(node) if node.kind() == NodeKind::Workstream => Reach::Stopped("Door".into()),
        _ => Reach::Unreachable("gone".into()),
    });
    for (parent, _) in relayers {
        holds.entry(parent).or_insert(Hold::Relays);
    }
    holds
}

pub(crate) async fn keep(
    mut events: rpc::Live,
    agents: Arc<agents::Agents>,
    reader: crate::digest::Reader,
) {
    let mut fold = Fold::default();
    let mut applied: BTreeSet<String> = BTreeSet::new();
    loop {
        let due = match events.recv().await {
            Ok(event) => match &event.data {
                EventData::AgentStatus(status) => {
                    fold.engaged() || !applied.is_empty() || status.status.kind == Kind::NeedsYou
                }
                EventData::RailChanged => fold.engaged() || !applied.is_empty(),
                data => fold.apply(data),
            },
            Err(RecvError::Lagged(_)) => true,
            Err(RecvError::Closed) => return,
        };
        if !due {
            continue;
        }
        let Ok(nodes) = reader.rail().await else {
            continue;
        };
        let holds = fold.holds(&nodes);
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
    use contracts::{Actor, Status, WaitingRecord};

    fn status(kind: Kind, weight: Option<Weight>) -> Status {
        Status {
            kind,
            label: "x".into(),
            since: 0,
            finished: "0".into(),
            waiting: weight.map(|weight| {
                Box::new(WaitingRecord {
                    weight,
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
            at: 0,
        }
    }

    fn holds(nodes: &[RailNode], asks: &[Message]) -> BTreeMap<String, Hold> {
        let mut fold = Fold::default();
        for ask in asks {
            fold.apply(&EventData::MessageSent(Box::new(ask.clone())));
        }
        fold.holds(nodes)
    }

    #[test]
    fn oap1_a_child_that_messages_its_door_waits_on_it() {
        let nodes = [
            door(false, Kind::NeedsYou),
            agent("c", Some("door"), Kind::NeedsYou, Some(Weight::Deep)),
        ];
        let placed = holds(&nodes, &[question(1, "c", "door")]);
        assert_eq!(
            placed.get("c"),
            Some(&Hold::Blocked("waits on door".into()))
        );
        assert_eq!(placed.get("door"), Some(&Hold::NeedsYou(String::new())));
    }

    #[test]
    fn oap1_a_terminal_only_ask_is_the_child_and_the_door_holds_nothing() {
        let nodes = [
            door(false, Kind::NeedsYou),
            agent("c", Some("door"), Kind::NeedsYou, Some(Weight::Deep)),
        ];
        let placed = holds(&nodes, &[]);
        assert_eq!(placed.get("c"), Some(&Hold::NeedsYou(String::new())));
        assert_eq!(placed.get("door"), Some(&Hold::Relays));
    }

    #[test]
    fn oap1_a_native_dialog_echoed_by_the_door_is_the_child_ask() {
        let nodes = [
            door(false, Kind::NeedsYou),
            agent("c", Some("door"), Kind::NeedsYou, Some(Weight::Quick)),
        ];
        let placed = holds(&nodes, &[]);
        assert_eq!(placed.get("c"), Some(&Hold::NeedsYou(String::new())));
        assert_eq!(placed.get("door"), Some(&Hold::Relays));
    }

    #[test]
    fn oap1_two_children_and_one_merged_question_give_the_door_one_entry() {
        let nodes = [
            door(false, Kind::NeedsYou),
            agent("a", Some("door"), Kind::Idle, None),
            agent("b", Some("door"), Kind::Idle, None),
        ];
        let placed = holds(
            &nodes,
            &[question(1, "a", "door"), question(2, "b", "door")],
        );
        assert_eq!(
            placed.get("a"),
            Some(&Hold::Blocked("waits on door".into()))
        );
        assert_eq!(
            placed.get("b"),
            Some(&Hold::Blocked("waits on door".into()))
        );
        assert_eq!(placed.get("door"), Some(&Hold::NeedsYou(String::new())));
    }

    #[test]
    fn oap1_a_chain_gives_the_door_the_one_entry() {
        let nodes = [
            door(false, Kind::NeedsYou),
            agent("sub", Some("door"), Kind::Idle, None),
            agent("g", Some("sub"), Kind::Idle, None),
        ];
        let placed = holds(
            &nodes,
            &[question(1, "g", "sub"), question(2, "sub", "door")],
        );
        assert_eq!(placed.get("g"), Some(&Hold::Blocked("waits on sub".into())));
        assert_eq!(
            placed.get("sub"),
            Some(&Hold::Blocked("waits on door".into()))
        );
        assert_eq!(placed.get("door"), Some(&Hold::NeedsYou(String::new())));
    }

    #[test]
    fn oap2_a_stopped_door_leaves_the_ask_with_the_child() {
        let child = agent("c", Some("door"), Kind::Idle, None);
        let asks = [question(1, "c", "door")];
        let placed = holds(&[door(true, Kind::Idle), child.clone()], &asks);
        assert_eq!(
            placed.get("c"),
            Some(&Hold::NeedsYou("Door stopped · 1 waiting".into()))
        );
        assert_eq!(placed.get("door"), None);
        let placed = holds(&[child], &asks);
        assert_eq!(
            placed.get("c"),
            Some(&Hold::NeedsYou("can't reach door: gone".into()))
        );
    }

    #[test]
    fn oap2_a_restarted_door_takes_the_ask_back() {
        let child = agent("c", Some("door"), Kind::Idle, None);
        let mut fold = Fold::default();
        fold.apply(&EventData::MessageSent(Box::new(question(1, "c", "door"))));
        let stopped = fold.holds(&[door(true, Kind::Idle), child.clone()]);
        assert!(matches!(stopped.get("c"), Some(Hold::NeedsYou(_))));
        let started = fold.holds(&[door(false, Kind::Idle), child]);
        assert_eq!(
            started.get("c"),
            Some(&Hold::Blocked("waits on door".into()))
        );
    }

    #[test]
    fn oap3_a_door_that_answers_the_child_itself_holds_nothing() {
        let nodes = [
            door(false, Kind::Idle),
            agent("c", Some("door"), Kind::Idle, None),
        ];
        let mut fold = Fold::default();
        fold.apply(&EventData::MessageSent(Box::new(question(1, "c", "door"))));
        let mut answer = question(2, "door", "c");
        answer.kind = MessageKind::Note;
        fold.apply(&EventData::MessageSent(Box::new(answer)));
        assert!(fold.holds(&nodes).is_empty());
        assert!(!fold.engaged());
    }

    #[test]
    fn oap3_the_forwarded_answer_clears_the_door_and_starts_the_child() {
        let waiting = [
            door(false, Kind::NeedsYou),
            agent("c", Some("door"), Kind::NeedsYou, Some(Weight::Deep)),
        ];
        let mut fold = Fold::default();
        fold.apply(&EventData::MessageSent(Box::new(question(1, "c", "door"))));
        let before = fold.holds(&waiting);
        assert_eq!(before.get("door"), Some(&Hold::NeedsYou(String::new())));
        let mut forward = question(2, "door", "c");
        forward.kind = MessageKind::Note;
        fold.apply(&EventData::MessageSent(Box::new(forward)));
        let answered = [
            door(false, Kind::Working),
            agent("c", Some("door"), Kind::Working, None),
        ];
        assert!(fold.holds(&answered).is_empty());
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
                let placed = fold.holds(&[
                    door(stopped, door_kind),
                    agent("c", Some("door"), child_kind, weight),
                ]);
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
