use contracts::Status;
use contracts::agent::{NodeKind, Ordinal, RailNode};
use contracts::message::MessageStatus;

use super::Reported;
use super::cut;
use super::projection::Projection;
use super::state::{DigestNode, DigestState};

#[derive(Clone, Copy)]
pub(super) struct NodeRef<'a> {
    pub(super) id: &'a str,
    pub(super) name: &'a str,
    pub(super) kind: NodeKind,
    pub(super) parent: Option<&'a str>,
    pub(super) status: Option<&'a Status>,
    pub(super) attempt: Option<&'a Ordinal>,
    pub(super) status_revision: Option<&'a Ordinal>,
    pub(super) terminal_id: Option<&'a str>,
}

impl<'a> NodeRef<'a> {
    pub(super) fn binding(self) -> crate::store::Binding {
        (
            self.attempt.map_or(0, Ordinal::get),
            self.status_revision.map_or(0, Ordinal::get),
        )
    }

    pub(super) fn is_end(self) -> bool {
        self.status.is_some_and(|status| {
            status.kind == contracts::Kind::Done
                || (status.kind == contracts::Kind::Error && self.terminal_id.is_none())
        })
    }

    pub(super) fn link(self, project_key: &str) -> Option<String> {
        if project_key.is_empty() {
            return None;
        }
        let kind = match self.kind {
            NodeKind::Agent => "agent",
            NodeKind::Workstream => "workstream",
            NodeKind::Group | NodeKind::Extension => return None,
        };
        Some(contracts::link::object_link(kind, self.id, project_key))
    }

    pub(super) fn label(self) -> String {
        self.status
            .map_or_else(String::new, |status| status.label.clone())
    }
}

impl<'a> From<&'a RailNode> for NodeRef<'a> {
    fn from(node: &'a RailNode) -> Self {
        let door = node.door();
        Self {
            id: node.base.id.as_str(),
            name: node.base.name.as_str(),
            kind: node.kind(),
            parent: node.base.parent.as_deref(),
            status: door.and_then(|d| d.status.as_ref()),
            attempt: door.and_then(|d| d.attempt.as_ref()),
            status_revision: door.and_then(|d| d.status_revision.as_ref()),
            terminal_id: door.and_then(|d| d.terminal_id.as_deref()),
        }
    }
}

impl<'a> From<&'a DigestNode> for NodeRef<'a> {
    fn from(node: &'a DigestNode) -> Self {
        Self {
            id: node.id.as_str(),
            name: node.name.as_str(),
            kind: node.kind,
            parent: node.parent.as_deref(),
            status: node.status.as_ref(),
            attempt: node.attempt.as_ref(),
            status_revision: node.status_revision.as_ref(),
            terminal_id: node.terminal_id.as_deref(),
        }
    }
}

#[derive(Clone, Copy)]
pub(super) struct MessageRef<'a> {
    pub(super) at: i64,
    pub(super) status: MessageStatus,
    pub(super) body: &'a str,
}

pub(super) trait View {
    fn node(&self, id: &str) -> Option<NodeRef<'_>>;
    fn children(&self, parent: &str) -> Vec<NodeRef<'_>>;
    fn pairs(&self) -> Vec<(NodeRef<'_>, NodeRef<'_>)>;
    fn todos_of(&self, child: &str) -> u32;
    fn newest_pad(&self, child: &str) -> i64;
    fn pads_after(
        &self,
        child: &str,
        after: Option<i64>,
        max_pads: usize,
        max_name_bytes: usize,
        cut_mark: &str,
    ) -> (Vec<String>, Option<i64>);
    fn latest_message(&self, child: &str, meta: &str) -> Option<MessageRef<'_>>;
    fn latest_question_at(&self, child: &str) -> Option<i64>;
    fn completed_of(&self, child: &str) -> Option<&(String, i64, i64, String)>;
    fn undelivered_of(&self, child: &str) -> Option<&str>;
    fn report_of(&self, _child: &str) -> Option<&Reported> {
        None
    }
    fn project_key(&self) -> &str;
}

impl View for Projection<'_> {
    fn node(&self, id: &str) -> Option<NodeRef<'_>> {
        Projection::node(self, id).map(NodeRef::from)
    }

    fn children(&self, parent: &str) -> Vec<NodeRef<'_>> {
        Projection::children(self, parent)
            .iter()
            .filter_map(|&(_, index)| self.nodes.get(index).copied().map(NodeRef::from))
            .collect()
    }

    fn pairs(&self) -> Vec<(NodeRef<'_>, NodeRef<'_>)> {
        Projection::pairs(self)
            .map(|(meta, child)| (NodeRef::from(meta), NodeRef::from(child)))
            .collect()
    }

    fn todos_of(&self, child: &str) -> u32 {
        self.ids
            .get(child)
            .and_then(|&index| self.todos.get(index))
            .copied()
            .unwrap_or(0)
    }

    fn newest_pad(&self, child: &str) -> i64 {
        let Some(node) = Projection::node(self, child) else {
            return i64::MIN;
        };
        self.written(node)
            .last()
            .map_or(i64::MIN, |&(_, pad)| self.pad_time(pad))
    }

    fn pads_after(
        &self,
        child: &str,
        after: Option<i64>,
        max_pads: usize,
        max_name_bytes: usize,
        cut_mark: &str,
    ) -> (Vec<String>, Option<i64>) {
        let Some(node) = Projection::node(self, child) else {
            return (Vec::new(), None);
        };
        let written = self.written(node);
        let first = written
            .partition_point(|&(_, pad)| after.is_some_and(|after| self.pad_time(pad) <= after));
        let written = written.get(first..).unwrap_or_default();
        let newest = written.last().map(|&(_, pad)| self.pad_time(pad));
        let mut pads = Vec::new();
        if written.len() > max_pads {
            pads.extend(
                written
                    .iter()
                    .skip(written.len().saturating_sub(max_pads))
                    .map(|&(_, pad)| cut(self.pad_name(pad), max_name_bytes)),
            );
            pads.push(cut_mark.to_owned());
        } else {
            pads.extend(
                written
                    .iter()
                    .map(|&(_, pad)| cut(self.pad_name(pad), max_name_bytes)),
            );
        }
        (pads, newest)
    }

    fn latest_message(&self, child: &str, meta: &str) -> Option<MessageRef<'_>> {
        let index = *self.ids.get(child)?;
        let &(_, msg_idx) = self.messages.get(&(index, meta))?;
        let message = *self.message_text.get(msg_idx)?;
        Some(MessageRef {
            at: message.at,
            status: message.status,
            body: message.body.as_str(),
        })
    }

    fn latest_question_at(&self, child: &str) -> Option<i64> {
        let &index = self.ids.get(child)?;
        self.questions.get(index).copied().flatten()
    }

    fn completed_of(&self, child: &str) -> Option<&(String, i64, i64, String)> {
        let &index = self.ids.get(child)?;
        self.completed.get(index).copied().flatten()
    }

    fn undelivered_of(&self, child: &str) -> Option<&str> {
        self.undelivered.get(child).copied()
    }

    fn project_key(&self) -> &str {
        self.project_key
    }
}

impl View for DigestState {
    fn node(&self, id: &str) -> Option<NodeRef<'_>> {
        self.agent_node(id).map(NodeRef::from)
    }

    fn children(&self, parent: &str) -> Vec<NodeRef<'_>> {
        self.children_of(parent)
            .iter()
            .filter_map(|id| self.agent_node(id))
            .filter(|node| node.status.is_some())
            .map(NodeRef::from)
            .collect()
    }

    fn pairs(&self) -> Vec<(NodeRef<'_>, NodeRef<'_>)> {
        let mut pairs = Vec::new();
        for parent in self.nodes_in_order() {
            if !parent.is_agent() {
                continue;
            }
            for child_id in self.children_of(&parent.id) {
                if let Some(child) = self.agent_node(child_id)
                    && child.status.is_some()
                {
                    pairs.push((NodeRef::from(parent), NodeRef::from(child)));
                }
            }
        }
        pairs
    }

    fn todos_of(&self, child: &str) -> u32 {
        self.open_created_count(child)
    }

    fn newest_pad(&self, child: &str) -> i64 {
        self.agent_pads_of(child)
            .and_then(|set| set.last())
            .map_or(i64::MIN, |(at, _)| *at)
    }

    fn pads_after(
        &self,
        child: &str,
        after: Option<i64>,
        max_pads: usize,
        max_name_bytes: usize,
        cut_mark: &str,
    ) -> (Vec<String>, Option<i64>) {
        let Some(set) = self.agent_pads_of(child) else {
            return (Vec::new(), None);
        };
        let matching: Vec<(i64, &str)> = match after {
            Some(i64::MAX) => Vec::new(),
            Some(ts) => set
                .range((ts + 1, String::new())..)
                .map(|(at, name)| (*at, name.as_str()))
                .collect(),
            None => set.iter().map(|(at, name)| (*at, name.as_str())).collect(),
        };
        let newest = matching.last().map(|(at, _)| *at);
        let mut pads = Vec::new();
        if matching.len() > max_pads {
            pads.extend(
                matching
                    .iter()
                    .skip(matching.len().saturating_sub(max_pads))
                    .map(|(_, name)| cut(name, max_name_bytes)),
            );
            pads.push(cut_mark.to_owned());
        } else {
            pads.extend(matching.iter().map(|(_, name)| cut(name, max_name_bytes)));
        }
        (pads, newest)
    }

    fn latest_message(&self, child: &str, meta: &str) -> Option<MessageRef<'_>> {
        let message = DigestState::latest_message(self, child, meta)?;
        Some(MessageRef {
            at: message.at,
            status: message.status,
            body: message.body.as_str(),
        })
    }

    fn latest_question_at(&self, child: &str) -> Option<i64> {
        DigestState::latest_question_at(self, child)
    }

    fn completed_of(&self, child: &str) -> Option<&(String, i64, i64, String)> {
        DigestState::completed_of(self, child)
    }

    fn report_of(&self, child: &str) -> Option<&Reported> {
        DigestState::report_of(self, child)
    }

    fn undelivered_of(&self, child: &str) -> Option<&str> {
        DigestState::undelivered_of(self, child)
    }

    fn project_key(&self) -> &str {
        DigestState::project_key(self)
    }
}
