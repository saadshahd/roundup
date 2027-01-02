use std::ops::ControlFlow;

use super::*;

const LOOK_AGAIN: Duration = Duration::from_secs(1);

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

pub(super) fn next_look(
    shared: &Shared,
    looked: Result<Option<i64>, RpcError>,
) -> ControlFlow<(), Option<Instant>> {
    match looked {
        Ok(tick_at) => ControlFlow::Continue(tick_after(shared, tick_at)),
        Err(err) if matches!(err.code, code::NOT_FOUND | code::CONFLICT) => ControlFlow::Break(()),
        Err(err) => {
            log::warn!("agents: {REGISTERED}: {err}");
            ControlFlow::Continue(Some(Instant::now() + LOOK_AGAIN))
        }
    }
}

fn tick_after(shared: &Shared, tick_at: Option<i64>) -> Option<Instant> {
    tick_at.map(|at| {
        let wait = u64::try_from(at - (shared.clock)()).unwrap_or(0);
        Instant::now() + Duration::from_millis(wait)
    })
}
