use std::collections::{BTreeSet, HashMap, HashSet};

use contracts::agent::{NodeKind, Ordinal, RailNode, StatusEvent};
use contracts::message::{Message, MessageKind, MessageStatus};
use contracts::pad::PadRow;
use contracts::todo::{Todo, TodoRow};
use contracts::{Actor, ActorKind, Kind, Status, Touch, Verb};

use super::Reported;

const SETTLED_TOKEN: &str = "settlement:";
const STOP_TOKEN: &str = "settlement-stop:";

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct DigestNode {
    pub id: String,
    pub name: String,
    pub kind: NodeKind,
    pub parent: Option<String>,
    pub status: Option<Status>,
    pub attempt: Option<Ordinal>,
    pub status_revision: Option<Ordinal>,
    pub terminal_id: Option<String>,
}

impl From<&RailNode> for DigestNode {
    fn from(node: &RailNode) -> Self {
        Self {
            id: node.base.id.clone(),
            name: node.base.name.clone(),
            kind: node.kind(),
            parent: node.base.parent.clone(),
            status: node.status().cloned(),
            attempt: node.attempt(),
            status_revision: node.status_revision(),
            terminal_id: node.terminal_id(),
        }
    }
}

impl DigestNode {
    pub fn is_agent(&self) -> bool {
        match self.kind {
            NodeKind::Group | NodeKind::Extension => false,
            NodeKind::Agent => true,
            NodeKind::Workstream => self.attempt.is_some(),
        }
    }

    pub fn is_end(&self) -> bool {
        self.status.as_ref().is_some_and(|status| {
            status.kind == Kind::Done || (status.kind == Kind::Error && self.terminal_id.is_none())
        })
    }

    pub fn has_ended(&self) -> bool {
        self.is_end() && self.terminal_id.is_none()
    }

    pub fn is_busy(&self) -> bool {
        self.status
            .as_ref()
            .is_some_and(|s| matches!(s.kind, Kind::Working | Kind::Blocked | Kind::NeedsYou))
    }

    pub fn is_unsettled(&self) -> bool {
        let errored = self
            .status
            .as_ref()
            .is_some_and(|status| status.kind == Kind::Error);
        self.is_busy()
            || (self.kind == NodeKind::Agent
                && !self.is_end()
                && !errored
                && !self.has_finished_turn())
    }

    pub fn has_finished_turn(&self) -> bool {
        self.status.as_ref().is_some_and(|s| s.finished != "0")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TodoSummary {
    pub done: bool,
    pub creator_agent: Option<String>,
    pub owner_agent: Option<String>,
    pub home: Option<String>,
}

impl TodoSummary {
    fn from_fields(done: bool, creator: &Actor, owner: Option<&Actor>, home: Option<&str>) -> Self {
        Self {
            done,
            creator_agent: (creator.kind == ActorKind::Agent).then(|| creator.id.clone()),
            owner_agent: owner
                .filter(|actor| actor.kind == ActorKind::Agent)
                .map(|actor| actor.id.clone()),
            home: home.map(str::to_owned),
        }
    }
}

impl From<&Todo> for TodoSummary {
    fn from(todo: &Todo) -> Self {
        Self::from_fields(
            todo.done,
            &todo.creator,
            todo.owner.as_ref(),
            todo.home.as_deref(),
        )
    }
}

impl From<&TodoRow> for TodoSummary {
    fn from(todo: &TodoRow) -> Self {
        Self::from_fields(
            todo.done,
            &todo.creator,
            todo.owner.as_ref(),
            todo.home.as_deref(),
        )
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageSummary {
    pub id: u32,
    pub at: i64,
    pub status: MessageStatus,
    pub body: String,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PadSummary {
    pub updated_at: i64,
    pub writers: BTreeSet<String>,
}

#[derive(Default, Debug)]
pub struct TodoDelta {
    pub digest_children: Vec<String>,
    pub fact_children: Vec<String>,
}

#[derive(Default, Debug)]
pub struct RailDelta {
    pub changed_children: Vec<String>,
    pub removed_pairs: Vec<(String, String)>,
    pub affected_doors: Vec<String>,
}

pub struct InitialInputs<'a> {
    pub nodes: &'a [RailNode],
    pub todos: &'a [TodoRow],
    pub pads: &'a [PadRow],
    pub touches: &'a [Touch],
    pub messages: &'a [Message],
    pub completed: HashMap<String, (String, i64, i64, String)>,
    pub undelivered: HashMap<String, String>,
    pub stalled: HashSet<String>,
    pub compactions: HashMap<String, u64>,
    pub project_key: String,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct DigestState {
    nodes: HashMap<String, DigestNode>,
    node_order: HashMap<String, usize>,
    children: HashMap<String, Vec<String>>,
    doors: HashSet<String>,
    door_busy_children: HashMap<String, usize>,
    door_finished_children: HashMap<String, usize>,

    todos: HashMap<u32, TodoSummary>,
    open_created: HashMap<String, u32>,
    open_owned: HashMap<String, usize>,
    open_unassigned: HashMap<String, usize>,

    pads: HashMap<String, PadSummary>,
    agent_pads: HashMap<String, BTreeSet<(i64, String)>>,

    latest_messages: HashMap<(String, String), MessageSummary>,
    latest_questions: HashMap<String, i64>,
    pending_to: HashMap<String, HashSet<u32>>,
    daemon_fact_notes: HashSet<(String, String)>,
    stop_notes: HashMap<(String, String), HashMap<u32, MessageStatus>>,
    settled_notes: HashSet<(String, String)>,

    completed: HashMap<String, (String, i64, i64, String)>,
    undelivered: HashMap<String, String>,
    reports: HashMap<String, Reported>,
    stalled: HashSet<String>,
    compactions: HashMap<String, u64>,

    project_key: String,
}

impl DigestState {
    pub fn build(inputs: InitialInputs<'_>) -> Self {
        let mut state = Self {
            completed: inputs.completed,
            undelivered: inputs.undelivered,
            stalled: inputs.stalled,
            compactions: inputs
                .compactions
                .into_iter()
                .filter(|(_, count)| *count > 0)
                .collect(),
            project_key: inputs.project_key,
            ..Self::default()
        };
        state.set_rail(inputs.nodes.iter().map(DigestNode::from).collect());
        for todo in inputs.todos {
            state.upsert_todo_summary(todo.id, TodoSummary::from(todo));
        }
        let mut writers_by_pad: HashMap<&str, BTreeSet<String>> = HashMap::new();
        for touch in inputs.touches {
            if touch.verb == Verb::Wrote
                && let Some(name) = touch.item.strip_prefix("pad:")
            {
                writers_by_pad
                    .entry(name)
                    .or_default()
                    .insert(touch.actor.id.clone());
            }
        }
        for pad in inputs.pads {
            let writers = writers_by_pad.remove(pad.name.as_str()).unwrap_or_default();
            state.fold_pad_upsert(&pad.name, pad.updated_at, writers);
        }
        for message in inputs.messages {
            state.fold_message(message);
        }
        state
    }

    fn set_rail(&mut self, nodes: Vec<DigestNode>) {
        self.nodes.clear();
        self.node_order.clear();
        self.children.clear();
        self.doors.clear();
        self.door_busy_children.clear();
        self.door_finished_children.clear();
        for (order, node) in nodes.into_iter().enumerate() {
            if node.kind == NodeKind::Workstream {
                self.doors.insert(node.id.clone());
            }
            if let Some(parent) = &node.parent {
                self.children
                    .entry(parent.clone())
                    .or_default()
                    .push(node.id.clone());
            }
            self.node_order.insert(node.id.clone(), order);
            self.nodes.insert(node.id.clone(), node);
        }
        let agent_ids: Vec<String> = self
            .nodes
            .values()
            .filter(|node| node.kind == NodeKind::Agent)
            .map(|node| node.id.clone())
            .collect();
        for id in agent_ids {
            let Some(node) = self.nodes.get(&id) else {
                continue;
            };
            let (busy, finished) = (self.unsettled(node), node.has_finished_turn());
            if !busy && !finished {
                continue;
            }
            let Some(parent) = node.parent.clone() else {
                continue;
            };
            for door in self.ancestor_doors(&parent) {
                if busy {
                    *self.door_busy_children.entry(door.clone()).or_insert(0) += 1;
                }
                if finished {
                    *self.door_finished_children.entry(door).or_insert(0) += 1;
                }
            }
        }
    }

    pub fn replace_rail(&mut self, nodes: Vec<RailNode>) -> RailDelta {
        let old_nodes = std::mem::take(&mut self.nodes);
        let new_nodes: Vec<DigestNode> = nodes.iter().map(DigestNode::from).collect();
        self.set_rail(new_nodes);

        let mut delta = RailDelta::default();
        let mut doors = HashSet::new();
        let mut changed = HashSet::new();

        for (id, old) in &old_nodes {
            let Some(new) = self.nodes.get(id) else {
                if let Some(parent) = &old.parent {
                    delta.removed_pairs.push((parent.clone(), id.clone()));
                    for door in self.ancestor_doors(parent) {
                        doors.insert(door);
                    }
                }
                continue;
            };
            if old.parent != new.parent
                && let Some(old_parent) = &old.parent
            {
                delta.removed_pairs.push((old_parent.clone(), id.clone()));
                for door in self.ancestor_doors(old_parent) {
                    doors.insert(door);
                }
            }
            if old != new {
                changed.insert(id.clone());
                for door in self.ancestor_doors(id) {
                    doors.insert(door);
                }
            }
        }
        for (id, new) in &self.nodes {
            if !old_nodes.contains_key(id) {
                changed.insert(id.clone());
                for door in self.ancestor_doors(id) {
                    doors.insert(door);
                }
            }
            if new.kind == NodeKind::Workstream
                && old_nodes
                    .get(id)
                    .is_none_or(|old| old.kind != NodeKind::Workstream)
            {
                doors.insert(id.clone());
                if let Some(kids) = self.children.get(id) {
                    for kid in kids {
                        changed.insert(kid.clone());
                    }
                }
            }
        }
        let mut changed_children: Vec<String> = changed.into_iter().collect();
        changed_children.sort_by_key(|id| self.node_order.get(id).copied().unwrap_or(usize::MAX));
        delta.changed_children = changed_children;
        delta.affected_doors = doors.into_iter().collect();
        delta
    }

    pub fn fold_agent_status(&mut self, status: &StatusEvent) -> bool {
        let Some(node) = self.nodes.get(&status.id) else {
            return false;
        };
        let was_busy = self.unsettled(node);
        let (was_finished, now_finished, parent) = {
            let Some(node) = self.nodes.get_mut(&status.id) else {
                return false;
            };
            let was_finished = node.has_finished_turn();
            node.status = Some(status.status.clone());
            node.attempt = Some(status.attempt.clone());
            node.status_revision = Some(status.status_revision.clone());
            if status.ended {
                node.terminal_id = None;
            }
            let parent = (node.kind == NodeKind::Agent)
                .then(|| node.parent.clone())
                .flatten();
            (was_finished, node.has_finished_turn(), parent)
        };
        self.count_unsettled(&status.id, was_busy);
        if was_finished != now_finished
            && let Some(parent) = parent
        {
            for door in self.ancestor_doors(&parent) {
                if was_finished && !now_finished {
                    decrement_usize(&mut self.door_finished_children, &door);
                } else if !was_finished && now_finished {
                    *self.door_finished_children.entry(door).or_insert(0) += 1;
                }
            }
        }
        true
    }

    fn unsettled(&self, node: &DigestNode) -> bool {
        node.is_busy() || (node.is_unsettled() && !self.undelivered.contains_key(&node.id))
    }

    fn count_unsettled(&mut self, id: &str, was: bool) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        let now = self.unsettled(node);
        let Some(parent) = (node.kind == NodeKind::Agent && was != now)
            .then(|| node.parent.clone())
            .flatten()
        else {
            return;
        };
        for door in self.ancestor_doors(&parent) {
            if was {
                decrement_usize(&mut self.door_busy_children, &door);
            } else {
                *self.door_busy_children.entry(door).or_insert(0) += 1;
            }
        }
    }

    pub fn fold_rail_renamed(&mut self, id: &str, name: &str) {
        if let Some(node) = self.nodes.get_mut(id) {
            node.name = name.to_owned();
        }
    }

    pub fn fold_todo_upsert(&mut self, todo: &Todo) -> TodoDelta {
        self.upsert_todo_summary(todo.id, TodoSummary::from(todo))
    }

    pub fn fold_todo_delete(&mut self, id: u32) -> TodoDelta {
        let mut delta = TodoDelta::default();
        if let Some(old) = self.todos.remove(&id) {
            self.remove_todo_counts(&old, &mut delta);
        }
        delta
    }

    fn upsert_todo_summary(&mut self, id: u32, next: TodoSummary) -> TodoDelta {
        let mut delta = TodoDelta::default();
        if let Some(old) = self.todos.get(&id).cloned() {
            if old == next {
                return delta;
            }
            self.remove_todo_counts(&old, &mut delta);
        }
        self.add_todo_counts(&next, &mut delta);
        self.todos.insert(id, next);
        delta
    }

    fn add_todo_counts(&mut self, summary: &TodoSummary, delta: &mut TodoDelta) {
        if summary.done {
            return;
        }
        if let Some(creator) = &summary.creator_agent {
            *self.open_created.entry(creator.clone()).or_insert(0) += 1;
            push_unique(&mut delta.digest_children, creator);
        }
        if let Some(owner) = &summary.owner_agent {
            *self.open_owned.entry(owner.clone()).or_insert(0) += 1;
            push_unique(&mut delta.fact_children, owner);
        } else if let Some(home) = &summary.home {
            *self.open_unassigned.entry(home.clone()).or_insert(0) += 1;
        }
    }

    fn remove_todo_counts(&mut self, summary: &TodoSummary, delta: &mut TodoDelta) {
        if summary.done {
            return;
        }
        if let Some(creator) = &summary.creator_agent {
            decrement_u32(&mut self.open_created, creator);
            push_unique(&mut delta.digest_children, creator);
        }
        if let Some(owner) = &summary.owner_agent {
            decrement_usize(&mut self.open_owned, owner);
            push_unique(&mut delta.fact_children, owner);
        } else if let Some(home) = &summary.home {
            decrement_usize(&mut self.open_unassigned, home);
        }
    }

    pub fn fold_pad_upsert(
        &mut self,
        name: &str,
        updated_at: i64,
        writers: BTreeSet<String>,
    ) -> Vec<String> {
        let mut affected = Vec::new();
        if let Some(old) = self.pads.remove(name) {
            for writer in &old.writers {
                self.remove_agent_pad(writer, old.updated_at, name);
                push_unique(&mut affected, writer);
            }
        }
        for writer in &writers {
            self.agent_pads
                .entry(writer.clone())
                .or_default()
                .insert((updated_at, name.to_owned()));
            push_unique(&mut affected, writer);
        }
        self.pads.insert(
            name.to_owned(),
            PadSummary {
                updated_at,
                writers,
            },
        );
        affected
    }

    pub fn fold_pad_delete(&mut self, name: &str) -> Vec<String> {
        let mut affected = Vec::new();
        if let Some(old) = self.pads.remove(name) {
            for writer in &old.writers {
                self.remove_agent_pad(writer, old.updated_at, name);
                push_unique(&mut affected, writer);
            }
        }
        affected
    }

    fn remove_agent_pad(&mut self, writer: &str, updated_at: i64, name: &str) {
        let empty = if let Some(set) = self.agent_pads.get_mut(writer) {
            set.remove(&(updated_at, name.to_owned()));
            set.is_empty()
        } else {
            false
        };
        if empty {
            self.agent_pads.remove(writer);
        }
    }

    pub fn fold_message(&mut self, message: &Message) {
        if message.from.kind == ActorKind::Agent {
            if message.kind == MessageKind::Question {
                self.latest_questions
                    .entry(message.from.id.clone())
                    .and_modify(|at| *at = (*at).max(message.at))
                    .or_insert(message.at);
            }
            let key = (message.from.id.clone(), message.to.clone());
            let replace = self
                .latest_messages
                .get(&key)
                .is_none_or(|have| have.id <= message.id);
            if replace {
                self.latest_messages.insert(
                    key,
                    MessageSummary {
                        id: message.id,
                        at: message.at,
                        status: message.status,
                        body: message.body.clone(),
                    },
                );
            }
        }
        if message.status == MessageStatus::Pending {
            self.pending_to
                .entry(message.to.clone())
                .or_default()
                .insert(message.id);
        } else if let Some(set) = self.pending_to.get_mut(&message.to) {
            set.remove(&message.id);
            if set.is_empty() {
                self.pending_to.remove(&message.to);
            }
        }
        if message.from == Actor::daemon() && message.kind == MessageKind::Note {
            self.daemon_fact_notes
                .insert((message.to.clone(), message.body.clone()));
        }
        if message.body.contains(STOP_TOKEN) {
            for marker in extract_markers(&message.body, STOP_TOKEN) {
                self.stop_notes
                    .entry((message.to.clone(), marker.to_owned()))
                    .or_default()
                    .insert(message.id, message.status);
            }
        }
        if message.body.contains(SETTLED_TOKEN) {
            for marker in extract_markers(&message.body, SETTLED_TOKEN) {
                self.settled_notes
                    .insert((message.to.clone(), marker.to_owned()));
            }
        }
    }

    pub fn set_completed(&mut self, id: &str, value: Option<(String, i64, i64, String)>) {
        match value {
            Some(text) => {
                self.completed.insert(id.to_owned(), text);
            }
            None => {
                self.completed.remove(id);
            }
        }
    }

    pub fn replace_undelivered(&mut self, next: HashMap<String, String>) -> Vec<String> {
        let mut changed = Vec::new();
        for (id, cause) in &next {
            if self.undelivered.get(id) != Some(cause) {
                changed.push(id.clone());
            }
        }
        for id in self.undelivered.keys() {
            if !next.contains_key(id) {
                changed.push(id.clone());
            }
        }
        let unsettled: Vec<bool> = changed
            .iter()
            .map(|id| self.nodes.get(id).is_some_and(|node| self.unsettled(node)))
            .collect();
        self.undelivered = next;
        for (id, was) in changed.iter().zip(unsettled) {
            self.count_unsettled(id, was);
        }
        changed
    }

    pub fn set_stalled(&mut self, id: &str, is_stalled: bool) {
        if is_stalled {
            self.stalled.insert(id.to_owned());
        } else {
            self.stalled.remove(id);
        }
    }

    pub fn replace_stalled(&mut self, next: HashSet<String>) {
        self.stalled = next;
    }

    pub fn set_compactions(&mut self, id: &str, count: u64) {
        if count > 0 {
            self.compactions.insert(id.to_owned(), count);
        } else {
            self.compactions.remove(id);
        }
    }

    pub fn replace_compactions(&mut self, next: HashMap<String, u64>) -> Vec<String> {
        let next: HashMap<String, u64> = next.into_iter().filter(|(_, count)| *count > 0).collect();
        let mut changed = Vec::new();
        for (id, count) in &next {
            if self.compactions.get(id) != Some(count) {
                changed.push(id.clone());
            }
        }
        self.compactions = next;
        changed
    }

    pub fn node(&self, id: &str) -> Option<&DigestNode> {
        self.nodes.get(id)
    }

    pub fn node_order(&self, id: &str) -> usize {
        self.node_order.get(id).copied().unwrap_or(usize::MAX)
    }

    pub fn nodes_in_order(&self) -> Vec<&DigestNode> {
        let mut nodes: Vec<(usize, &DigestNode)> = self
            .nodes
            .values()
            .map(|node| (self.node_order(&node.id), node))
            .collect();
        nodes.sort_unstable_by_key(|(order, _)| *order);
        nodes.into_iter().map(|(_, node)| node).collect()
    }

    pub fn doors(&self) -> &HashSet<String> {
        &self.doors
    }

    pub fn door_has_busy_child(&self, door: &str) -> bool {
        self.door_busy_children.contains_key(door)
    }

    pub fn door_has_finished_child(&self, door: &str) -> bool {
        self.door_finished_children.contains_key(door)
    }

    pub fn ancestor_doors(&self, id: &str) -> Vec<String> {
        let mut found = Vec::new();
        let mut at = Some(id);
        let bound = self.nodes.len().max(1);
        for _ in 0..bound {
            let Some(current) = at else { break };
            if self.doors.contains(current) {
                found.push(current.to_owned());
            }
            at = self
                .nodes
                .get(current)
                .and_then(|node| node.parent.as_deref());
        }
        found
    }

    pub fn descendants(&self, door: &str) -> Vec<&DigestNode> {
        let mut found = Vec::new();
        let mut stack = vec![door];
        while let Some(parent) = stack.pop() {
            let Some(kids) = self.children.get(parent) else {
                continue;
            };
            for child_id in kids {
                let Some(node) = self.nodes.get(child_id) else {
                    continue;
                };
                if node.kind == NodeKind::Agent {
                    found.push(node);
                }
                stack.push(node.id.as_str());
            }
        }
        found
    }

    pub fn children_of(&self, parent: &str) -> &[String] {
        self.children.get(parent).map_or(&[], Vec::as_slice)
    }

    pub fn todo_count(&self) -> usize {
        self.todos.len()
    }

    pub fn todo_ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.todos.keys().copied()
    }

    pub fn pad_exists(&self, name: &str) -> bool {
        self.pads.contains_key(name)
    }

    pub fn open_created_count(&self, agent: &str) -> u32 {
        self.open_created.get(agent).copied().unwrap_or(0)
    }

    pub fn open_owned_count(&self, agent: &str) -> usize {
        self.open_owned.get(agent).copied().unwrap_or(0)
    }

    pub fn open_unassigned_count(&self, door: &str) -> usize {
        self.open_unassigned.get(door).copied().unwrap_or(0)
    }

    pub fn has_agent_reported(&self, child: &str, door: &str) -> bool {
        self.latest_messages
            .contains_key(&(child.to_owned(), door.to_owned()))
    }

    pub fn has_daemon_fact_note(&self, door: &str, body: &str) -> bool {
        self.daemon_fact_notes
            .contains(&(door.to_owned(), body.to_owned()))
    }

    pub fn pending_to(&self, id: &str) -> Option<&HashSet<u32>> {
        self.pending_to.get(id)
    }

    pub fn stop_note_state(&self, door: &str, marker: &str) -> (bool, bool) {
        let Some(notes) = self.stop_notes.get(&(door.to_owned(), marker.to_owned())) else {
            return (false, false);
        };
        notes
            .values()
            .fold((false, false), |(waiting, told), status| match status {
                MessageStatus::Pending => (true, told),
                _ => (waiting, true),
            })
    }

    pub fn has_settled_note(&self, door: &str, marker: &str) -> bool {
        self.settled_notes
            .contains(&(door.to_owned(), marker.to_owned()))
    }

    pub fn stalled(&self) -> &HashSet<String> {
        &self.stalled
    }

    pub fn undelivered(&self) -> &HashMap<String, String> {
        &self.undelivered
    }

    pub fn compactions(&self) -> &HashMap<String, u64> {
        &self.compactions
    }

    pub(crate) fn agent_node(&self, id: &str) -> Option<&DigestNode> {
        self.nodes.get(id).filter(|node| node.is_agent())
    }

    pub(crate) fn agent_pads_of(&self, agent: &str) -> Option<&BTreeSet<(i64, String)>> {
        self.agent_pads.get(agent)
    }

    pub(crate) fn latest_message(&self, child: &str, meta: &str) -> Option<&MessageSummary> {
        self.latest_messages
            .get(&(child.to_owned(), meta.to_owned()))
    }

    pub(crate) fn latest_question_at(&self, child: &str) -> Option<i64> {
        self.latest_questions.get(child).copied()
    }

    pub(crate) fn completed_of(&self, child: &str) -> Option<&(String, i64, i64, String)> {
        self.completed.get(child)
    }

    pub fn set_report(&mut self, child: &str, report: Option<Reported>) {
        match report {
            Some(report) => self.reports.insert(child.to_owned(), report),
            None => self.reports.remove(child),
        };
    }

    pub(crate) fn report_of(&self, child: &str) -> Option<&Reported> {
        self.reports.get(child)
    }

    pub(crate) fn undelivered_of(&self, child: &str) -> Option<&str> {
        self.undelivered.get(child).map(String::as_str)
    }

    pub(crate) fn project_key(&self) -> &str {
        &self.project_key
    }
}

fn extract_markers<'a>(body: &'a str, prefix: &str) -> impl Iterator<Item = &'a str> {
    body.match_indices(prefix).filter_map(move |(at, _)| {
        let rest = &body[at + prefix.len()..];
        let end = rest.bytes().take_while(|b| b.is_ascii_hexdigit()).count();
        (end > 0).then(|| &rest[..end])
    })
}

fn push_unique(list: &mut Vec<String>, value: &str) {
    if !list.iter().any(|have| have == value) {
        list.push(value.to_owned());
    }
}

fn decrement_u32(map: &mut HashMap<String, u32>, key: &str) {
    if let Some(count) = map.get_mut(key) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            map.remove(key);
        }
    }
}

fn decrement_usize(map: &mut HashMap<String, usize>, key: &str) {
    if let Some(count) = map.get_mut(key) {
        *count = count.saturating_sub(1);
        if *count == 0 {
            map.remove(key);
        }
    }
}
