//! RC8901h, DCL5, A5482c: the reads of an Agent's live run view: stall, compaction and completed-turn text.

use std::sync::atomic::Ordering;

use super::*;

impl Agents {
    /// RC8901h: O(1) check whether any live Agent has crossed `limit_ms`.
    pub fn has_stalled(&self, limit_ms: i64) -> bool {
        let earliest = self.shared.rail_view.earliest_quiet.load(Ordering::Acquire);
        earliest != i64::MAX && (self.shared.clock)() - earliest >= limit_ms
    }

    /// RC8901h: whether one Agent is currently stalled.
    pub fn is_stalled(&self, id: &str, limit_ms: i64) -> bool {
        let Some(agent_id) = AgentId::parse(id) else {
            return false;
        };
        match self.shared.runs().get(&agent_id).map(|agent| &agent.slot) {
            Some(Slot::Running(run)) => {
                !run.ended()
                    && run
                        .view()
                        .quiet_since
                        .is_some_and(|at| (self.shared.clock)() - at >= limit_ms)
            }
            _ => false,
        }
    }

    /// RC8901h: revision incremented whenever a `PostCompact` raises a compaction count.
    pub fn compactions_revision(&self) -> u64 {
        self.shared
            .rail_view
            .compactions_rev
            .load(Ordering::Acquire)
    }

    /// RC8901h: revision incremented whenever an instruction delivery state changes.
    pub fn undelivered_revision(&self) -> u64 {
        self.shared
            .rail_view
            .undelivered_rev
            .load(Ordering::Acquire)
    }

    /// RC8901h: one Agent's completed-compaction count.
    pub fn compactions_of(&self, id: &str) -> u64 {
        let Some(agent_id) = AgentId::parse(id) else {
            return 0;
        };
        match self.shared.runs().get(&agent_id).map(|agent| &agent.slot) {
            Some(Slot::Running(run)) if !run.ended() => run.view().compactions,
            _ => 0,
        }
    }

    /// RC8901h: one Agent's last completed turn text, without scanning every Agent.
    pub fn completed_text_of(&self, id: &str) -> Option<(String, i64, i64, String)> {
        let agent_id = AgentId::parse(id)?;
        let runs = self.shared.runs();
        let Slot::Running(run) = &runs.get(&agent_id)?.slot else {
            return None;
        };
        if run.ended() {
            return None;
        }
        let (turn, started, ended, text) = run.view().completed.as_deref()?;
        Some((
            format!("{}:{turn}", run.attempt()),
            *started,
            *ended,
            text.clone(),
        ))
    }

    /// DCL5: the live Agents whose turn has shown no activity for `limit_ms` and has no tool call
    /// or background work running, on each Adapter's own clock.
    pub fn stalled(&self, limit_ms: i64) -> std::collections::HashSet<String> {
        self.shared
            .runs()
            .iter()
            .filter_map(|(id, agent)| match &agent.slot {
                Slot::Running(run)
                    if !run.ended()
                        && run
                            .view()
                            .quiet_since
                            .is_some_and(|at| (self.shared.clock)() - at >= limit_ms) =>
                {
                    Some(id.to_string())
                }
                _ => None,
            })
            .collect()
    }

    /// DCL5: live Rail id to how many compactions its Adapter saw finish.
    pub fn compactions(&self) -> HashMap<String, u64> {
        self.shared
            .runs()
            .iter()
            .filter_map(|(id, agent)| match &agent.slot {
                Slot::Running(run) if !run.ended() && run.view().compactions > 0 => {
                    Some((id.to_string(), run.view().compactions))
                }
                _ => None,
            })
            .collect()
    }

    /// U7946b: Rail id to the cause its first prompt was not delivered, while it was not.
    pub fn undelivered_prompts(&self) -> HashMap<String, String> {
        self.shared.undelivered_prompts()
    }

    /// A5482c: live Rail id to (Attempt/turn identity, turn start/end in Unix milliseconds, final text).
    /// The Adapter supplies the text; this reads no Terminal and parses no vendor records.
    pub fn completed_text(&self) -> HashMap<String, (String, i64, i64, String)> {
        self.shared
            .runs()
            .iter()
            .filter_map(|(id, agent)| {
                let Slot::Running(run) = &agent.slot else {
                    return None;
                };
                if run.ended() {
                    return None;
                }
                let (turn, started, ended, text) = run.view().completed.as_deref()?;
                Some((
                    id.to_string(),
                    (
                        format!("{}:{turn}", run.attempt()),
                        *started,
                        *ended,
                        text.clone(),
                    ),
                ))
            })
            .collect()
    }
}
