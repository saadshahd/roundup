use tokio::time::Instant;

use crate::agent::{Agent, Run, Runs, Slot};
use crate::core::{State, here};
use crate::ending::{Ending, RailPublication};
use crate::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rest {
    pub(crate) since: i64,
    pub(crate) typed: Option<Instant>,
}

impl Shared {
    pub(crate) fn rest(&self, run: &Run) -> Option<Rest> {
        let status = run.view().status.as_ref()?;
        let busy = status.kind != Kind::Idle
            || run.ended()
            || run.closing()
            || run.steer().is_some()
            || run.first().awaiting_first_turn();
        (!busy).then(|| Rest {
            since: status.since,
            typed: self.terminals.last_user_input(run.terminal_id()),
        })
    }

    pub(crate) fn holds_unsent_input(&self, terminal: &str) -> bool {
        self.terminals
            .read_screen(terminal, None)
            .map_or(true, |screen| jobs::prompt_holds_text(&screen.lines))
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
        if !node.can_resume()
            || self.rest(run) != Some(chosen)
            || self.holds_unsent_input(run.terminal_id())
        {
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
