use contracts::agent::{ExtensionNode, ExtensionState, NodeBase, RailNode, Role};
use contracts::extension::Capability;
use serde_json::Value;
use std::collections::HashMap;

use super::Host;

pub(super) fn node_id(dir: &str) -> String {
    format!("ext:{dir}")
}

pub(super) fn has_node(loaded: &super::Loaded) -> bool {
    !loaded.off
        && [Capability::Panel, Capability::Service]
            .iter()
            .any(|capability| loaded.granted.contains(capability))
}

impl Host {
    pub(super) fn placed(&self, agent: String, dir: &str) {
        self.placements.lock().insert(agent.clone(), dir.to_owned());
        self.keep_placement(agent, dir);
    }

    fn keep_placement(&self, agent: String, dir: &str) {
        if let Some(path) = &self.placed_file {
            let _ = super::record::update(path, |kept: &mut HashMap<String, String>| {
                kept.insert(agent, dir.to_owned()).as_deref() != Some(dir)
            });
        }
    }

    pub(crate) fn placed_if_new(&self, agent: &str, dir: &str) {
        let new = {
            let mut placements = self.placements.lock();
            let new = !placements.contains_key(agent);
            placements
                .entry(agent.to_owned())
                .or_insert_with(|| dir.to_owned());
            new
        };
        if new {
            self.keep_placement(agent.to_owned(), dir);
        }
    }

    pub(crate) fn on_rail(&self, tree: Vec<RailNode>) -> Vec<RailNode> {
        let state = self.state.lock();
        let may_place: Vec<String> = state
            .loaded
            .iter()
            .filter(|(_, loaded)| {
                [Capability::AgentsPlace, Capability::Ci]
                    .iter()
                    .any(|capability| loaded.granted.contains(capability))
            })
            .map(|(dir, _)| node_id(dir))
            .collect();
        let nodes: Vec<RailNode> = state
            .loaded
            .iter()
            .filter(|(_, loaded)| has_node(loaded))
            .map(|(dir, loaded)| {
                let supervised = state
                    .supervised
                    .get(dir)
                    .filter(|_| Self::is_service(loaded))
                    .map(|supervision| supervision.phase.read());
                let (state, supervision) = match supervised {
                    Some((state, line)) => (state, Some(line)),
                    None if loaded.live.is_some() => (ExtensionState::Running, None),
                    None => (ExtensionState::Stopped, None),
                };
                RailNode {
                    base: NodeBase {
                        id: node_id(dir),
                        name: loaded.name.clone(),
                        ..NodeBase::default()
                    },
                    role: Role::Extension(ExtensionNode {
                        state,
                        supervision,
                        health: loaded.health.clone(),
                        panel: loaded.shown.is_some(),
                    }),
                }
            })
            .collect();
        drop(state);
        if nodes.is_empty() {
            return tree;
        }
        let placements = self.placements.lock();
        let mut segments: Vec<(Option<usize>, Vec<RailNode>)> = Vec::new();
        for node in tree {
            if node.parent.is_none() {
                let owner = placements.get(&node.id).and_then(|dir| {
                    nodes
                        .iter()
                        .position(|ext| ext.id == node_id(dir) && may_place.contains(&ext.id))
                });
                segments.push((owner, vec![node]));
            } else if let Some((_, segment)) = segments.last_mut() {
                segment.push(node);
            }
        }
        let mut out: Vec<RailNode> = Vec::new();
        let mut order = 0;
        for (_, segment) in segments.iter_mut().filter(|(owner, _)| owner.is_none()) {
            if let Some(head) = segment.first_mut() {
                head.order = order;
            }
            order += 1;
            out.append(segment);
        }
        for (at, mut ext) in nodes.into_iter().enumerate() {
            ext.order = order;
            order += 1;
            let id = ext.id.clone();
            out.push(ext);
            let placed = segments.iter_mut().filter(|(owner, _)| *owner == Some(at));
            for (index, (_, segment)) in placed.enumerate() {
                if let Some(head) = segment.first_mut() {
                    head.parent = Some(id.clone());
                    head.order = u32::try_from(index).unwrap_or(u32::MAX);
                }
                out.append(segment);
            }
        }
        out
    }

    pub(super) fn without_parent(params: &mut Value) {
        if let Some(object) = params.as_object_mut() {
            object.remove("parent");
        }
    }

    pub(super) fn without_todo(params: &mut Value) -> Option<u32> {
        let todo = params.as_object_mut()?.remove("todo")?;
        todo.as_u64().and_then(|todo| u32::try_from(todo).ok())
    }
}
