pub(crate) mod fold;
mod run;
mod states;
use std::collections::HashMap;
use std::sync::atomic::{AtomicU64, Ordering};

use contracts::agent::Stray;
pub(crate) use run::{Fold, Run, Slot};

use crate::claude_code::toolcall::Tracked;
use crate::id::AgentId;
use crate::{Channel, resume_wait::Resume};

pub(crate) struct Agent {
    pub(crate) slot: Slot,
    pub(crate) facts: Facts,
}

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) channel: Option<(String, Channel)>,
    pub(crate) wait: Option<u32>,
    pub(crate) waits: Vec<contracts::agent::Wait>,
    pub(crate) ask: Option<crate::ask_holder::Hold>,
    pub(crate) resume: Option<Resume>,
    pub(crate) strays: Vec<Stray>,
    pub(crate) tool_call: Option<Tracked>,
    edits: Vec<Edit>,
    pub(crate) starts: crate::worktree::Starts,
    pub(crate) before: Option<(crate::worktree::Before, u64)>,
    pub(crate) transcript: Option<crate::claude_code::overview_cache::Transcript>,
    pub(crate) prompts: Vec<crate::permission_advice::Prompt>,
}

struct Edit {
    path: String,
    order: u64,
}

static WRITES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn last_write() -> u64 {
    WRITES.load(Ordering::Acquire)
}

impl Facts {
    pub(crate) fn record(&mut self, path: String) {
        let order = WRITES.fetch_add(1, Ordering::AcqRel) + 1;
        self.edits.retain(|each| each.path != path);
        self.edits.push(Edit { path, order });
    }

    pub(crate) fn edits(&self) -> Vec<String> {
        self.edits.iter().map(|edit| edit.path.clone()).collect()
    }

    pub(crate) fn written_after(&self, order: u64) -> impl Iterator<Item = &str> {
        self.edits
            .iter()
            .filter(move |edit| edit.order > order)
            .map(|edit| edit.path.as_str())
    }
}

pub(crate) trait Runs {
    fn slot(&self, id: &str) -> Option<&Slot>;
    fn slot_mut(&mut self, id: &str) -> Option<&mut Slot>;
    fn put(&mut self, id: &str, slot: Slot);
    fn take(&mut self, id: &str) -> Option<Slot>;
    fn agent(&self, id: &str) -> Option<&Agent>;
    fn agent_mut(&mut self, id: &str) -> Option<&mut Agent>;
    fn forget(&mut self, id: &str) -> Option<Agent>;
}

impl Runs for HashMap<AgentId, Agent> {
    fn slot(&self, id: &str) -> Option<&Slot> {
        self.agent(id)
            .map(|agent| &agent.slot)
            .filter(|slot| !matches!(slot, Slot::Gone))
    }

    fn slot_mut(&mut self, id: &str) -> Option<&mut Slot> {
        self.agent_mut(id)
            .map(|agent| &mut agent.slot)
            .filter(|slot| !matches!(slot, Slot::Gone))
    }

    fn take(&mut self, id: &str) -> Option<Slot> {
        self.slot_mut(id)
            .map(|slot| std::mem::replace(slot, Slot::Gone))
    }

    fn put(&mut self, id: &str, slot: Slot) {
        let Some(id) = AgentId::parse(id) else {
            return;
        };
        match self.get_mut(&id) {
            Some(agent) => agent.slot = slot,
            None => {
                self.insert(
                    id,
                    Agent {
                        slot,
                        facts: Facts::default(),
                    },
                );
            }
        }
    }

    fn agent(&self, id: &str) -> Option<&Agent> {
        self.get(&AgentId::parse(id)?)
    }

    fn agent_mut(&mut self, id: &str) -> Option<&mut Agent> {
        self.get_mut(&AgentId::parse(id)?)
    }

    fn forget(&mut self, id: &str) -> Option<Agent> {
        self.remove(&AgentId::parse(id)?)
    }
}
