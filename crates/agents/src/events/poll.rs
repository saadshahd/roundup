use super::*;
use crate::program_turn::{LoggedCommand, Subagent};

pub(super) fn every(period: Duration) -> tokio::time::Interval {
    let mut ticks = tokio::time::interval(period);
    ticks.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    ticks
}

impl Shared {
    pub(super) fn table_read_of(&self, id: &str) -> Arc<tokio::sync::Notify> {
        let mut polls = self
            .events
            .table_reads
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        Arc::clone(polls.entry(id.to_owned()).or_default())
    }

    pub(crate) fn wake_table_read(&self, id: &str) {
        self.table_read_of(id).notify_one();
    }
}

impl crate::core::State<'_> {
    fn start_screen(&self, id: &str) -> Option<Vec<String>> {
        let terminal = match self.runs().slot(id) {
            Some(Slot::Running(run))
                if !run.ended()
                    && (run.view().status_source == crate::StatusSource::HooksUntilPrompt
                        || run.view().reads_screen) =>
            {
                run.terminal_id().to_owned()
            }
            _ => return None,
        };
        self.shared()
            .terminals
            .read_screen(&terminal, None)
            .ok()
            .map(|screen| screen.lines)
    }
}

impl Shared {
    pub(super) async fn start_screen_on_core(self: &Arc<Self>, id: &str) -> Option<Vec<String>> {
        let id = id.to_owned();
        self.on_state(here!(), move |state| state.start_screen(&id))
            .await
    }

    pub(super) fn open_agents(&self, id: &str) -> Vec<Subagent> {
        match self.runs().slot(id) {
            Some(Slot::Running(run)) if !run.ended() => run.view().open_agents.clone(),
            _ => Vec::new(),
        }
    }

    pub(super) fn open_commands(&self, id: &str) -> Vec<LoggedCommand> {
        match self.runs().slot(id) {
            Some(Slot::Running(run)) if !run.ended() => run.view().open_commands.clone(),
            _ => Vec::new(),
        }
    }

    pub(super) async fn close_ended<T: Send + 'static>(
        &self,
        id: &str,
        attempt: &str,
        open: Vec<T>,
        over: fn(&T) -> Option<serde_json::Value>,
    ) {
        let read =
            crate::lane::unlaned().joined(move || open.iter().filter_map(over).collect::<Vec<_>>());
        let ended = match read.await {
            Ok(ended) => ended,
            Err(err) => return log::warn!("agents: {id}: its open work is unread: {err}"),
        };
        for stop in ended {
            if let Err(err) = self.observe(Actor::daemon(), id, attempt, Observation::Signal(stop))
                && !matches!(err.code, code::NOT_FOUND | code::CONFLICT)
            {
                log::warn!("agents: {id}: ended work stays open: {err}");
            }
        }
    }

    pub(in crate::events) async fn poll_processes(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        tick_at: Option<i64>,
        max_age: Duration,
    ) -> Result<Option<i64>, RpcError> {
        let key = id.to_owned();
        let looked = self
            .on_state(here!(), move |state| {
                let runs = state.runs();
                let Some(Slot::Running(run)) = runs.slot(&key) else {
                    return Err(tick_at);
                };
                if run.ended() || !run.view().needs_snapshot {
                    return Err(tick_at.or(run.view().next_due));
                }
                Ok(state.shared().terminals.program_pid(run.terminal_id()))
            })
            .await;
        let root = match looked {
            Ok(root) => root,
            Err(tick_at) => return Ok(tick_at),
        };
        let Some(root) = root else {
            return self.observe(
                Actor::daemon(),
                id,
                attempt,
                Observation::Processes {
                    root: 0,
                    table: Ok(Vec::new()),
                },
            );
        };
        let table = match self.ps_rows(max_age).await {
            Ok(snapshot) => Ok(claude_code::background::snapshot(
                &snapshot.with_etime(),
                snapshot.at,
            )),
            Err(err) => Err(crate::Error::ProcessTableUnreadable(err)),
        };
        self.observe(
            Actor::daemon(),
            id,
            attempt,
            Observation::Processes { root, table },
        )
    }
}

pub(super) fn ended_run_answer(
    name: &str,
    observation: &Observation,
) -> Result<Option<i64>, RpcError> {
    match observation {
        Observation::Signal(payload) if payload["hook_event_name"] == "SessionEnd" => Ok(None),
        _ => Err(RpcError::not_found(format!("{name} has ended"))),
    }
}
