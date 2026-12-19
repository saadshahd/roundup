//! The Rail's nodes by id, for the walks that climb to a Workstream.
use std::collections::HashMap;

use contracts::agent::{NodeKind, RailNode};

pub(crate) struct RailIndex<'a> {
    by_id: HashMap<&'a str, &'a RailNode>,
}

impl<'a> RailIndex<'a> {
    pub(crate) fn new(nodes: &'a [RailNode]) -> Self {
        Self {
            by_id: nodes.iter().map(|node| (node.id.as_str(), node)).collect(),
        }
    }

    pub(crate) fn get(&self, id: &str) -> Option<&'a RailNode> {
        self.by_id.get(id).copied()
    }

    pub(crate) fn contains(&self, id: &str) -> bool {
        self.by_id.contains_key(id)
    }

    /// The nearest Workstream at or above `id`. A Group on the way is climbed past, as is any
    /// other node that is not a Workstream.
    pub(crate) fn workstream_of(&self, id: &str) -> Option<&'a RailNode> {
        let start = self.get(id)?;
        std::iter::once(start)
            .chain(self.ancestors(start))
            .find(|node| node.kind() == NodeKind::Workstream)
    }

    /// The nodes above `node`, nearest first.
    pub(crate) fn ancestors(&self, node: &'a RailNode) -> impl Iterator<Item = &'a RailNode> {
        node.ancestors_by(|id| self.get(id))
    }

    /// Whether `node` sits below `scope`, a node's id; every node sits below the whole `"project"`.
    pub(crate) fn is_under(&self, node: &'a RailNode, scope: &str) -> bool {
        scope == "project" || self.ancestors(node).any(|above| above.id == scope)
    }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::rewind::belongs;

    fn node(id: &str, parent: &str) -> RailNode {
        serde_json::from_value(json!({
            "id": id, "kind": "agent", "name": id, "parent": parent, "order": 0,
            "status": null, "attempt": null, "status_revision": null, "terminal_id": null,
            "worktree": null, "can_resume": false, "channel": null, "work": null,
            "stray": [], "model": null, "effort": null
        }))
        .unwrap()
    }

    #[test]
    fn ran1_a_looped_rail_ends_every_walk_up() {
        let nodes = [node("a", "b"), node("b", "a")];
        assert!(!belongs(&nodes, &nodes[0], "door"));
        let index = RailIndex::new(&nodes);
        assert!(index.workstream_of("a").is_none());
        assert!(index.is_under(&nodes[0], "b"));
        assert!(!index.is_under(&nodes[0], "door"));
    }
}
