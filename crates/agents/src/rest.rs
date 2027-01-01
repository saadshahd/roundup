use tokio::time::Instant;

use contracts::agent::WaitKind;

use crate::agent::{Agent, Facts, Run, Runs, Slot};
use crate::core::{State, here};
use crate::ending::{Ending, RailPublication};
use crate::shown_status::shown_status;
use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rest {
    pub(crate) kind: Kind,
    pub(crate) since: i64,
    pub(crate) typed: Option<Instant>,
    pub(crate) typed_beside: Option<Instant>,
}

impl Shared {
    pub(crate) fn rest(&self, node: &RailNode, run: &Run, facts: &Facts) -> Option<Rest> {
        let status = shown_status(run.view().status.as_ref()?, facts.wait, facts.ask.as_ref());
        let can_wake = node.can_resume()
            && node.machine().is_none()
            && models::adapter(node.engine().as_deref())
                .is_ok_and(|adapter| adapter == models::Adapter::ClaudeCode);
        let waits_on_own_work = run
            .view()
            .waits
            .iter()
            .any(|wait| matches!(wait.kind, WaitKind::Shell | WaitKind::BackgroundAgents));
        let in_use = !matches!(status.kind, Kind::Idle | Kind::Blocked)
            || waits_on_own_work
            || run.ended()
            || run.closing()
            || run.relaunching()
            || run.steer().is_some()
            || run.first().awaiting_first_turn();
        (can_wake && !in_use).then(|| Rest {
            kind: status.kind,
            since: status.since,
            typed: self.terminals.last_user_input(run.terminal_id()),
            typed_beside: self.terminals.last_user_input_in_owned_by(&node.id),
        })
    }

    pub(crate) async fn put_to_sleep(
        self: &Arc<Self>,
        id: &str,
        rest: Rest,
    ) -> Result<(), RpcError> {
        self.end_with(
            Actor::daemon(),
            id,
            Ending::Asleep(rest),
            RailPublication::Immediate,
        )
        .await
    }

    pub(crate) fn mark_asleep(
        &self,
        rail: &mut rail::Rail,
        runs: &mut HashMap<id::AgentId, Agent>,
        node: &RailNode,
        actor: &Actor,
        chosen: Rest,
    ) -> Result<String, RpcError> {
        let id = node.id.as_str();
        let in_use = || RpcError::conflict(format!("{id} is in use again"));
        let Some(Agent {
            slot: Slot::Running(run),
            facts,
        }) = runs.agent_mut(id)
        else {
            return Err(in_use());
        };
        if self.rest(node, run, facts) != Some(chosen) || !self.at_empty_prompt(run.terminal_id()) {
            return Err(in_use());
        }
        let slept = run.fall_asleep((self.clock)()).ok_or_else(in_use)?;
        run.begin_closing();
        self.rail_view.set_quiet(id, None);
        self.publish_status(run, facts, id, actor, slept)?;
        if let Some(end) = run.kept_end() {
            rail.record_run_end(rail::agent_id(id)?, &end)?;
        }
        Ok(run.terminal_id().to_owned())
    }

    fn falling_asleep(state: &State<'_>, id: &str) -> bool {
        matches!(state.runs().slot(id), Some(Slot::Running(run)) if run.closing() && run.asleep().is_some())
    }

    pub(crate) async fn until_slept(self: &Arc<Self>, id: &str) {
        loop {
            let changed = self.events.observed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            let target = id.to_owned();
            if !self
                .on_state(here!(), move |state| Self::falling_asleep(state, &target))
                .await
            {
                return;
            }
            changed.await;
        }
    }

    pub(crate) async fn sleeps_or_wakes(self: &Arc<Self>, id: &str) -> bool {
        let id = id.to_owned();
        self.on_state(here!(), move |state| {
            if Self::falling_asleep(state, &id) {
                return true;
            }
            let slept = rail::agent_id(&id)
                .and_then(|agent| state.rail().run_end(agent))
                .ok()
                .flatten()
                .is_some_and(|end| end.ended_by == contracts::agent::EndedBy::Asleep);
            slept
                && match state.runs().slot(&id) {
                    None | Some(Slot::Gone | Slot::Resuming { .. }) => true,
                    Some(Slot::Running(run)) => run.ended(),
                    Some(_) => false,
                }
        })
        .await
    }
}
