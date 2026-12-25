use super::*;
use contracts::EventData;
use contracts::agent::{RailNode, Role};
use std::sync::PoisonError;

impl Shared {
    pub(super) fn stamp_acts(&self, nodes: &mut [RailNode]) {
        let acts = self
            .rail_view
            .acts
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        for node in nodes {
            if let Role::Agent(agent) = &mut node.role {
                let (call, pick) = acts.get(&node.base.id).copied().unwrap_or_default();
                agent.can_call_it_a_day = call;
                agent.can_pick_up = pick;
            }
        }
    }

    pub(super) fn set_acts(&self, next: HashMap<String, (bool, bool)>) {
        let moved = {
            let mut acts = self
                .rail_view
                .acts
                .lock()
                .unwrap_or_else(PoisonError::into_inner);
            let moved = *acts != next;
            *acts = next;
            moved
        };
        if moved {
            self.announce(crate::Actor::daemon(), EventData::RailChanged);
        }
    }
}
