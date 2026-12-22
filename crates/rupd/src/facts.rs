//! DCL5: the facts a Door learns once about a child, from the Rail, the Todos and the Messages:
//! the child ended with open Todos it owns and no report, or its turn stalled.

use std::collections::{HashMap, HashSet};

use contracts::message::Message;
use contracts::{Actor, Kind};
use messages::digest::{DigestNode, DigestState};
use serde_json::json;

use crate::digest::Reader;

pub use agents::STALL_MS;

/// What was already published, so each fact reaches its Door once while it holds.
#[derive(Default)]
pub struct Facts {
    ended: HashSet<String>,
    /// The children whose current stall was published; leaving the stalled set re-arms it.
    stalled: HashSet<String>,
    /// The children whose undelivered first prompt was published, by child and cause.
    undelivered: HashSet<String>,
    /// How many finished compactions of each child were published.
    compacted: HashMap<String, u64>,
    /// The children with a fact its Door refused, offered again at the next pass (DCL4): no event
    /// follows a refusal, so the caller owes a retry.
    failed: HashSet<String>,
}

struct Fact {
    door: String,
    /// The child the fact is about.
    of: String,
    child: String,
    body: String,
    count: u64,
}

impl Facts {
    fn door_of<'a>(&self, state: &'a DigestState, child: &'a DigestNode) -> Option<&'a str> {
        child
            .parent
            .as_deref()
            .filter(|id| state.doors().contains(*id))
    }

    fn ended_pending<'a>(&self, state: &'a DigestState, child: &'a DigestNode) -> Option<&'a str> {
        let door = self.door_of(state, child)?;
        if !child
            .status
            .as_ref()
            .is_some_and(|s| matches!(s.kind, Kind::Done | Kind::Error))
            || state.has_agent_reported(&child.id, door)
            || self.ended.contains(&Self::ended_key(door, child))
        {
            return None;
        }
        Some(door)
    }

    fn ended_key(door: &str, child: &DigestNode) -> String {
        format!(
            "{door}/{}/{}",
            child.id,
            child
                .attempt
                .as_ref()
                .map_or("", contracts::agent::Ordinal::as_str)
        )
    }

    fn ended_one(
        &self,
        state: &DigestState,
        child: &DigestNode,
        unpushed: Option<&str>,
    ) -> Option<Fact> {
        let door = self.ended_pending(state, child)?;
        let continued = messages::digest::continuation_in(state, child);
        let open = if continued.is_some() {
            0
        } else {
            state.open_owned_count(&child.id)
        };
        if open == 0 && unpushed.is_none() && continued.is_none() {
            return None;
        }
        let unassigned = state.open_unassigned_count(door);
        let mut body = if let Some(continued) = &continued {
            format!(
                "[ended] {} ended with no report, {continued}. No open Todos remain with it.",
                child.name
            )
        } else if open == 0 {
            format!("[ended] {} ended with no report.", child.name)
        } else {
            format!(
                "[ended] {} ended with {open} open Todos it owns and no report. Their owner is unchanged until you assign them; {unassigned} open Todos of this Workstream are unassigned. Reconcile them.",
                child.name
            )
        };
        if let Some(unpushed) = unpushed {
            body.push_str(&format!(
                " {unpushed} Resume it with `agent_resume` before its Worktree is removed."
            ));
        } else {
            body.push_str(" It is resumable: `agent_resume` continues its conversation.");
        }
        let key = Self::ended_key(door, child);
        if state.has_daemon_fact_note(door, &body) {
            return None;
        }
        Some(Fact {
            door: door.to_owned(),
            of: child.id.clone(),
            child: key,
            body,
            count: 0,
        })
    }

    fn stall_one(&self, state: &DigestState, child: &DigestNode) -> Option<Fact> {
        if !state.stalled().contains(&child.id) || self.stalled.contains(&child.id) {
            return None;
        }
        let door = self.door_of(state, child)?;
        Some(Fact {
            door: door.to_owned(),
            of: child.id.clone(),
            child: child.id.clone(),
            body: format!(
                "[stalled] {} is working but has shown no activity for ten minutes and runs no tool or background work. Decide whether to nudge, replace or accept it.",
                child.name
            ),
            count: 0,
        })
    }

    /// U7946b: one fact for a child whose first prompt was not delivered, to its parent.
    fn undelivered_one(&self, state: &DigestState, child: &DigestNode) -> Option<Fact> {
        let cause = state.undelivered().get(&child.id)?;
        let parent = child.parent.as_deref()?;
        let body = format!(
            "[undelivered] {} never received its first prompt: {cause}. Decide whether to send it again or replace it.",
            child.name
        );
        let key = format!("{}/{cause}", child.id);
        (!self.undelivered.contains(&key) && !state.has_daemon_fact_note(parent, &body)).then(
            || Fact {
                door: parent.to_owned(),
                of: child.id.clone(),
                child: key,
                body,
                count: 0,
            },
        )
    }

    fn compaction_one(&self, state: &DigestState, child: &DigestNode) -> Option<Fact> {
        let count = *state.compactions().get(&child.id)?;
        if count <= self.compacted.get(&child.id).copied().unwrap_or(0) {
            return None;
        }
        let door = self.door_of(state, child)?;
        Some(Fact {
            door: door.to_owned(),
            of: child.id.clone(),
            child: child.id.clone(),
            body: format!(
                "[compacted] {} finished compacting its context (compaction {count}). Decide whether to hand off or continue.",
                child.name
            ),
            count,
        })
    }

    /// Re-arm published stall and compaction trackers for ids whose condition cleared.
    pub(crate) fn prune_stalled(&mut self, stalled: &HashSet<String>) {
        self.stalled.retain(|id| stalled.contains(id));
    }

    pub(crate) fn prune_compactions(&mut self, counts: &HashMap<String, u64>) {
        self.compacted
            .retain(|id, seen| counts.get(id).is_some_and(|count| count >= seen));
    }

    /// Publish facts for every node in `state` (used at startup and after lag recovery).
    pub async fn publish_all(&mut self, reader: &Reader, state: &DigestState) {
        self.prune_stalled(state.stalled());
        self.prune_compactions(state.compactions());
        let nodes = state.nodes_in_order();
        let ids: Vec<&str> = nodes.iter().map(|node| node.id.as_str()).collect();
        self.publish_for(reader, state, &ids).await;
    }

    /// The children whose fact a Door refused and that the next pass offers again.
    pub(crate) fn failed(&self) -> Vec<String> {
        self.failed.iter().cloned().collect()
    }

    /// RC8901h: publish facts only for `children`, in O(children.len()).
    pub async fn publish_for(&mut self, reader: &Reader, state: &DigestState, children: &[&str]) {
        if children.is_empty() {
            return;
        }
        for id in children {
            self.failed.remove(*id);
        }
        let mut due = Vec::new();
        for &id in children {
            let Some(child) = state.node(id) else {
                continue;
            };
            if self.ended_pending(state, child).is_none() {
                continue;
            }
            if reader
                .agents()
                .is_some_and(|agents| agents.is_continuing(id))
            {
                self.failed.insert(id.to_owned());
                continue;
            }
            let unpushed = match reader.agents() {
                Some(agents) => agents.unpushed_note(id).await,
                None => None,
            };
            if let Some(fact) = self.ended_one(state, child, unpushed.as_deref()) {
                due.push(fact);
            }
        }
        let ended = due.len();
        for &id in children {
            if let Some(child) = state.node(id)
                && let Some(fact) = self.stall_one(state, child)
            {
                due.push(fact);
            }
        }
        let stalls = due.len();
        for &id in children {
            if let Some(child) = state.node(id)
                && let Some(fact) = self.undelivered_one(state, child)
            {
                due.push(fact);
            }
        }
        let undelivered = due.len();
        for &id in children {
            if let Some(child) = state.node(id)
                && let Some(fact) = self.compaction_one(state, child)
            {
                due.push(fact);
            }
        }
        for (index, fact) in due.into_iter().enumerate() {
            let sent = reader
                .call::<Message>(
                    "message",
                    "message.send",
                    json!({"to": fact.door, "kind": "note", "body": fact.body}),
                    Actor::daemon(),
                )
                .await;
            match sent {
                Ok(_) if index < ended => {
                    self.ended.insert(fact.child);
                }
                Ok(_) if index >= undelivered => {
                    self.compacted.insert(fact.child, fact.count);
                }
                Ok(_) if index >= stalls => {
                    self.undelivered.insert(fact.child);
                }
                Ok(_) => {
                    self.stalled.insert(fact.child);
                }
                Err(err) => {
                    log::warn!("rupd: fact for {} not sent: {err}", fact.door);
                    self.failed.insert(fact.of);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use contracts::agent::RailNode;
    use messages::digest::InitialInputs;

    use super::*;

    fn node(id: &str, kind: &str, parent: Option<&str>, status: &str) -> RailNode {
        serde_json::from_value(json!({
            "id":id,"kind":kind,"name":id,"parent":parent,"order":0,
            "status":{"kind":status,"label":"","since":0,"finished":"0"},"attempt":"1",
            "status_revision":"1","terminal_id":null,"worktree":null,"can_resume":false,
            "yolo":false,"channel":null,"stray":[],"model":null,"effort":null,"work":null,"auto":false
        }))
        .unwrap()
    }

    fn state_with(
        nodes: &[RailNode],
        stalled: HashSet<String>,
        undelivered: HashMap<String, String>,
    ) -> DigestState {
        DigestState::build(InitialInputs {
            nodes,
            todos: &[],
            pads: &[],
            touches: &[],
            messages: &[],
            completed: HashMap::new(),
            undelivered,
            stalled,
            compactions: HashMap::new(),
            project_key: String::new(),
        })
    }

    #[test]
    fn u7946b_an_undelivered_prompt_is_told_to_its_parent_once() {
        let nodes = [
            node("door", "workstream", None, "working"),
            node("sub", "agent", Some("door"), "idle"),
        ];
        let mut facts = Facts::default();
        let state = state_with(
            &nodes,
            HashSet::new(),
            [("sub".to_owned(), "no SessionStart".to_owned())].into(),
        );
        let due: Vec<Fact> = ["door", "sub"]
            .into_iter()
            .filter_map(|id| facts.undelivered_one(&state, state.node(id)?))
            .collect();
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].door, "door");
        assert!(due[0].body.contains("sub") && due[0].body.contains("no SessionStart"));
        facts.undelivered.insert(due[0].child.clone());
        assert!(
            facts
                .undelivered_one(&state, state.node("sub").unwrap())
                .is_none()
        );
    }

    #[test]
    fn dcl5_a_stall_is_published_once_until_activity_clears_it() {
        let nodes = [
            node("door", "workstream", None, "working"),
            node("sub", "agent", Some("door"), "working"),
        ];
        let mut facts = Facts::default();
        let stalled: HashSet<String> = ["sub".to_owned(), "door".to_owned()].into();
        let state = state_with(&nodes, stalled.clone(), HashMap::new());
        let due: Vec<Fact> = ["door", "sub"]
            .into_iter()
            .filter_map(|id| facts.stall_one(&state, state.node(id)?))
            .collect();
        // The stalled Door has a row fact, not a Message to itself; only the child's reaches it.
        assert_eq!(due.len(), 1);
        assert_eq!(due[0].door, "door");
        assert!(due[0].body.contains("sub"));
        facts.stalled.insert(due[0].child.clone());
        assert!(
            facts
                .stall_one(&state, state.node("sub").unwrap())
                .is_none()
        );
        facts.prune_stalled(&HashSet::new());
        assert!(
            facts
                .stall_one(&state, state.node("sub").unwrap())
                .is_some(),
            "a new stall after activity is new"
        );
    }

    struct RailOf(Vec<RailNode>);

    #[async_trait::async_trait]
    impl rpc::Module for RailOf {
        fn namespaces(&self) -> &'static [&'static str] {
            &["agent", "rail"]
        }

        async fn call(
            &self,
            _: &rpc::Ctx,
            method: &str,
            _: serde_json::Value,
        ) -> Result<serde_json::Value, rpc::RpcError> {
            match method {
                "rail.tree" => Ok(serde_json::to_value(&self.0).unwrap()),
                _ => Err(rpc::RpcError::method_not_found(method)),
            }
        }
    }

    struct TypedOnly;

    #[async_trait::async_trait]
    impl messages::NoteInbox for TypedOnly {
        fn has_inbox(&self, _: &str) -> bool {
            false
        }

        async fn check(&self, _: &str) -> contracts::agent::Inbox {
            contracts::agent::Inbox::Ok
        }

        fn write(
            &self,
            _: &str,
            _: &[agents::claude_code::inbox::Entry],
        ) -> Result<(), contracts::agent::Inbox> {
            Ok(())
        }
    }

    #[tokio::test]
    async fn b11558_a_fact_for_an_agent_without_a_terminal_is_not_resent() {
        let nodes = [
            node("door", "workstream", None, "working"),
            node("sub", "agent", Some("door"), "working"),
        ];
        let dir = tempfile::tempdir().unwrap();
        let bus = rpc::Bus::new();
        let touches = Arc::new(provenance::Touches::in_memory().unwrap());
        let rail = Arc::new(RailOf(nodes.to_vec()));
        let messages = Arc::new(messages::Messages::open(dir.path(), bus.clone(), rail).unwrap());
        messages.set_inbox(Arc::new(TypedOnly));
        let modules: HashMap<&'static str, Arc<dyn rpc::Module>> =
            [("message", messages.clone() as Arc<dyn rpc::Module>)].into();
        let reader = Reader::new(&modules, bus, touches, None, String::new());
        let state = state_with(&nodes, ["sub".to_owned()].into(), HashMap::new());
        let mut facts = Facts::default();

        for _ in 0..10 {
            facts.publish_for(&reader, &state, &["sub"]).await;
            assert!(facts.failed().is_empty());
        }

        let thread = messages.thread("door").unwrap();
        assert_eq!(thread.len(), 1);
        assert_eq!(thread[0].status, contracts::message::MessageStatus::Pending);
    }
}
