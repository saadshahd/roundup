use contracts::agent::{
    ExtensionNode, ExtensionState, GroupNode, NodeBase, RailNode, RailVisibility, Role, SpawnGroup,
};
use contracts::extension::Capability;
use contracts::{Actor, EventData};
use rpc::RpcError;
use serde::{Deserialize, Serialize};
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

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub(super) struct Grouped {
    dir: String,
    key: String,
    name: String,
}

pub(super) fn group_id(dir: &str, key: &str) -> String {
    format!("ext:{dir}/group/{key}")
}

enum Item {
    Plain(Vec<RailNode>),
    Group {
        key: String,
        name: String,
        shown: bool,
        segments: Vec<Vec<RailNode>>,
    },
}

impl Host {
    pub(super) fn grouped(
        &self,
        daemon: &std::sync::Arc<crate::Daemon>,
        agent: String,
        dir: &str,
        group: SpawnGroup,
    ) {
        let id = group_id(dir, &group.key);
        let full = group.name.clone();
        let kept = Grouped {
            dir: dir.to_owned(),
            key: group.key,
            name: group.name,
        };
        self.groups.lock().insert(agent, kept);
        self.keep_groups();
        let first = agents::claude_code::first_group_name(&full);
        let new = {
            let mut names = self.names.lock();
            let new = !names.contains_key(&id);
            names.entry(id.clone()).or_insert_with(|| vec![first]);
            new
        };
        if new {
            self.keep_names();
            let daemon = std::sync::Arc::clone(daemon);
            tokio::spawn(async move {
                let Ok(better) = daemon.agents.group_names(&full).await else {
                    return;
                };
                daemon.extensions.names.lock().insert(id, better);
                daemon.extensions.keep_names();
                daemon.bus.emit(Actor::daemon(), EventData::RailChanged);
            });
        }
    }

    fn keep_names(&self) {
        if let Some(path) = &self.names_file {
            let now = self.names.lock().clone();
            let _ = super::record::update(path, |kept: &mut HashMap<String, Vec<String>>| {
                *kept = now;
                true
            });
        }
    }

    fn keep_groups(&self) {
        if let Some(path) = &self.groups_file {
            let now = self.groups.lock().clone();
            let _ = super::record::update(path, |kept: &mut HashMap<String, Grouped>| {
                *kept = now;
                true
            });
        }
    }

    pub(crate) fn released(&self, agent: &str) {
        if self.groups.lock().remove(agent).is_some() {
            self.keep_groups();
            self.placements.lock().remove(agent);
            if let Some(path) = &self.placed_file {
                let _ = super::record::update(path, |kept: &mut HashMap<String, String>| {
                    kept.remove(agent).is_some()
                });
            }
        }
    }

    pub(crate) fn refuse_group_edit(&self, method: &str, params: &Value) -> Result<(), RpcError> {
        if !matches!(
            method,
            "rail.rename" | "rail.remove" | "rail.removeSelection"
        ) {
            return Ok(());
        }
        let ids = params.get("ids").and_then(Value::as_array);
        let one = params.get("id").into_iter();
        let owned = one
            .chain(ids.into_iter().flatten())
            .filter_map(Value::as_str)
            .find(|id| {
                self.groups
                    .lock()
                    .values()
                    .any(|group| group_id(&group.dir, &group.key) == *id)
            });
        match owned {
            Some(_) => Err(RpcError::forbidden(
                "This group belongs to the extension that made it: it keeps the name and removes the group when its work ends.",
            )),
            None => Ok(()),
        }
    }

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
        let groups = self.groups.lock();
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
            let mut items: Vec<Item> = Vec::new();
            for (_, segment) in segments.iter_mut().filter(|(owner, _)| *owner == Some(at)) {
                let segment = std::mem::take(segment);
                let kept = segment
                    .first()
                    .and_then(|head| groups.get(&head.id))
                    .filter(|group| node_id(&group.dir) == id)
                    .cloned();
                let shown = segment
                    .first()
                    .is_some_and(|head| head.visibility == RailVisibility::Shown);
                let Some(kept) = kept else {
                    items.push(Item::Plain(segment));
                    continue;
                };
                let found = items.iter_mut().find_map(|item| match item {
                    Item::Group {
                        key,
                        name,
                        shown: any,
                        segments,
                    } if *key == kept.key => Some((name, any, segments)),
                    _ => None,
                });
                match found {
                    Some((name, any, segments)) => {
                        *name = kept.name;
                        *any |= shown;
                        segments.push(segment);
                    }
                    None => items.push(Item::Group {
                        key: kept.key,
                        name: kept.name,
                        shown,
                        segments: vec![segment],
                    }),
                }
            }
            for (index, item) in items.into_iter().enumerate() {
                let order = u32::try_from(index).unwrap_or(u32::MAX);
                match item {
                    Item::Plain(mut segment) => {
                        if let Some(head) = segment.first_mut() {
                            head.parent = Some(id.clone());
                            head.order = order;
                        }
                        out.append(&mut segment);
                    }
                    Item::Group {
                        key,
                        name,
                        shown,
                        segments,
                    } => {
                        let group_id = group_id(&id[4..], &key);
                        let short_names = self
                            .names
                            .lock()
                            .get(&group_id)
                            .filter(|names| !names.is_empty())
                            .cloned()
                            .unwrap_or_else(|| vec![agents::claude_code::first_group_name(&name)]);
                        if shown {
                            out.push(RailNode {
                                base: NodeBase {
                                    id: group_id.clone(),
                                    name: short_names
                                        .first()
                                        .cloned()
                                        .unwrap_or_else(|| name.clone()),
                                    parent: Some(id.clone()),
                                    order,
                                    ..NodeBase::default()
                                },
                                role: Role::Group(GroupNode {
                                    owner: Some(id[4..].to_owned()),
                                    short_names,
                                    full_name: name,
                                }),
                            });
                        }
                        for (inside, mut segment) in segments.into_iter().enumerate() {
                            if let Some(head) = segment.first_mut() {
                                head.parent =
                                    Some(if shown { group_id.clone() } else { id.clone() });
                                head.order = u32::try_from(inside).unwrap_or(u32::MAX);
                            }
                            out.append(&mut segment);
                        }
                    }
                }
            }
        }
        out
    }

    pub(super) fn without_parent(params: &mut Value) {
        if let Some(object) = params.as_object_mut() {
            object.remove("parent");
        }
    }

    pub(super) fn without_group(params: &mut Value) -> Option<SpawnGroup> {
        let group = params.as_object_mut()?.remove("group")?;
        serde_json::from_value::<SpawnGroup>(group)
            .ok()
            .filter(|group| !group.key.trim().is_empty() && !group.name.trim().is_empty())
    }

    pub(super) fn without_todo(params: &mut Value) -> Option<u32> {
        let todo = params.as_object_mut()?.remove("todo")?;
        todo.as_u64().and_then(|todo| u32::try_from(todo).ok())
    }
}
