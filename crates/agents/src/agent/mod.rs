pub(crate) mod fold;
mod run;
mod states;
use std::collections::{BTreeMap, HashMap};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};

use contracts::agent::Stray;
pub use run::ASLEEP;
pub(crate) use run::{Fold, Run, Slot, first_turn_status};
pub(crate) use states::Preface;

use crate::claude_code::toolcall::Tracked;
use crate::id::AgentId;
use crate::worktree::{PlacedSpot, Starts};
use crate::{Channel, resume_wait::Resume};

pub(crate) struct Agent {
    pub(crate) slot: Slot,
    pub(crate) facts: Facts,
}

#[derive(Default)]
pub(crate) struct Facts {
    pub(crate) spawned: Option<SpawnCall>,
    pub(crate) channel: Option<(String, Channel)>,
    pub(crate) wait: Option<u32>,
    pub(crate) waits: Vec<contracts::agent::Wait>,
    pub(crate) ask: Option<crate::ask_holder::Hold>,
    pub(crate) resume: Option<Resume>,
    pub(crate) preface: Option<Preface>,
    pub(crate) strays: Vec<Stray>,
    pub(crate) tool_call: Option<Tracked>,
    edits: Vec<Edit>,
    pub(crate) starts: Starts,
    posted: BTreeMap<String, Vec<PlacedSpot>>,
    unsaved: bool,
    pub(crate) before: Option<(crate::worktree::Before, u64)>,
    pub(crate) pre: std::collections::HashMap<String, Option<crate::worktree::Side>>,
    pub(crate) transcript: Option<crate::claude_code::overview_cache::Transcript>,
    pub(crate) prompts: Vec<crate::permission_advice::Prompt>,
}

#[derive(Clone)]
pub(crate) struct SpawnCall {
    pub(crate) name: Option<String>,
    pub(crate) order: Option<contracts::agent::Order>,
    pub(crate) prompt: Option<String>,
    pub(crate) branch: Option<String>,
    pub(crate) heard: bool,
}

struct Edit {
    path: String,
    order: u64,
}

#[derive(Default, serde::Serialize, serde::Deserialize)]
#[serde(default)]
struct Kept {
    edits: Vec<String>,
    starts: Starts,
    posted: BTreeMap<String, Vec<PlacedSpot>>,
}

static WRITES: AtomicU64 = AtomicU64::new(0);

pub(crate) fn last_write() -> u64 {
    WRITES.load(Ordering::Acquire)
}

impl Facts {
    pub(crate) fn record(&mut self, path: String) {
        let order = WRITES.fetch_add(1, Ordering::AcqRel) + 1;
        self.unsaved |= self.edits.last().is_none_or(|last| last.path != path);
        self.edits.retain(|each| each.path != path);
        self.edits.push(Edit { path, order });
    }

    pub(crate) fn start_at(&mut self, top: PathBuf, head: String) {
        if !self.starts.iter().any(|(each, _)| *each == top) {
            self.starts.push((top, head));
            self.unsaved = true;
        }
    }

    pub(crate) fn post(&mut self, source: String, spots: Vec<PlacedSpot>) {
        if spots.is_empty() {
            self.unsaved |= self.posted.remove(&source).is_some();
        } else if self.posted.get(&source) != Some(&spots) {
            self.posted.insert(source, spots);
            self.unsaved = true;
        }
    }

    pub(crate) fn posted(&self) -> Vec<(String, PlacedSpot)> {
        self.posted
            .iter()
            .flat_map(|(source, spots)| spots.iter().map(|spot| (source.clone(), spot.clone())))
            .collect()
    }

    pub(crate) fn unsaved(&self) -> bool {
        self.unsaved
    }

    pub(crate) fn take_unsaved(&mut self) -> Option<serde_json::Result<String>> {
        std::mem::take(&mut self.unsaved).then(|| {
            serde_json::to_string(&Kept {
                edits: self.edits(),
                starts: self.starts.clone(),
                posted: self.posted.clone(),
            })
        })
    }

    pub(crate) fn restored(json: &str) -> serde_json::Result<Self> {
        let kept: Kept = serde_json::from_str(json)?;
        Ok(Self {
            edits: kept
                .edits
                .into_iter()
                .map(|path| Edit { path, order: 0 })
                .collect(),
            starts: kept.starts,
            posted: kept.posted,
            ..Self::default()
        })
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
    fn facts_mut(&mut self, id: &str) -> Option<&mut Facts>;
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

    fn facts_mut(&mut self, id: &str) -> Option<&mut Facts> {
        let agent = self.entry(AgentId::parse(id)?).or_insert_with(|| Agent {
            slot: Slot::Gone,
            facts: Facts::default(),
        });
        Some(&mut agent.facts)
    }

    fn forget(&mut self, id: &str) -> Option<Agent> {
        self.remove(&AgentId::parse(id)?)
    }
}
