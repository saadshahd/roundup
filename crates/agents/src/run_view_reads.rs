use std::sync::atomic::Ordering;

use super::*;
use crate::core::here;

impl Agents {
    pub fn has_stalled(&self, limit_ms: i64) -> bool {
        let earliest = self.shared.rail_view.earliest_quiet.load(Ordering::Acquire);
        earliest != i64::MAX && (self.shared.clock)() - earliest >= limit_ms
    }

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
                        .is_some_and(|at| self.quiet_ms(at) >= limit_ms)
            }
            _ => false,
        }
    }

    #[must_use]
    pub fn silent_ms(&self, id: &str) -> Option<i64> {
        let agent_id = AgentId::parse(id)?;
        match self.shared.runs().get(&agent_id).map(|agent| &agent.slot) {
            Some(Slot::Running(run)) if !run.ended() => {
                run.view().last_signal.map(|at| self.quiet_ms(at))
            }
            _ => None,
        }
    }

    fn quiet_ms(&self, at: i64) -> i64 {
        self.shared
            .rail_view
            .sleeps
            .awake_ms((self.shared.clock)(), at)
    }

    pub async fn status_of(&self, id: &str) -> Option<Status> {
        let key = id.to_owned();
        self.shared
            .on_state(here!(), move |state| {
                let status = state.shared().node(&key).ok()?.status().cloned()?;
                Some(match state.runs().slot(&key) {
                    Some(Slot::Running(run)) => run.until_first_turn(status),
                    _ => status,
                })
            })
            .await
    }

    pub fn resync_view(&self) {
        let _ = self.shared.refreshed_tree();
    }

    pub fn compactions_revision(&self) -> u64 {
        self.shared
            .rail_view
            .compactions_rev
            .load(Ordering::Acquire)
    }

    pub fn undelivered_revision(&self) -> u64 {
        self.shared.view().undelivered_epoch
    }

    pub fn compactions_of(&self, id: &str) -> u64 {
        let Some(agent_id) = AgentId::parse(id) else {
            return 0;
        };
        match self.shared.runs().get(&agent_id).map(|agent| &agent.slot) {
            Some(Slot::Running(run)) if !run.ended() => run.view().compactions,
            _ => 0,
        }
    }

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

    pub fn is_working(&self, id: &str) -> bool {
        matches!(
            self.shared.runs().slot(id),
            Some(Slot::Running(run))
                if !run.closing()
                    && !run.ended()
                    && run.view().status.as_ref().is_none_or(|status| {
                        status.kind == Kind::Working && !crate::stop_asks(status.kind, &status.label)
                    })
        )
    }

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
                            .is_some_and(|at| self.quiet_ms(at) >= limit_ms) =>
                {
                    Some(id.to_string())
                }
                _ => None,
            })
            .collect()
    }

    pub async fn compactions(&self) -> HashMap<String, u64> {
        self.shared
            .on_state(here!(), |state| {
                state
                    .runs()
                    .iter()
                    .filter_map(|(id, agent)| match &agent.slot {
                        Slot::Running(run) if !run.ended() && run.view().compactions > 0 => {
                            Some((id.to_string(), run.view().compactions))
                        }
                        _ => None,
                    })
                    .collect()
            })
            .await
    }

    pub fn undelivered_prompts(&self) -> HashMap<String, String> {
        self.shared.undelivered_prompts()
    }

    pub async fn completed_text(&self) -> HashMap<String, (String, i64, i64, String)> {
        self.shared
            .on_state(here!(), |state| {
                state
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
            })
            .await
    }
}
