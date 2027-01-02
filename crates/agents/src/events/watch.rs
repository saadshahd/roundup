use std::ops::ControlFlow;

use super::*;

const START_SCREEN_READ: Duration = Duration::from_millis(500);
const SCREEN_SETTLE: Duration = Duration::from_millis(150);
const OPEN_AGENT_READ: Duration = Duration::from_secs(2);
const OPEN_COMMAND_READ: Duration = Duration::from_millis(500);
const LOOK_AGAIN: Duration = Duration::from_secs(1);

pub(crate) async fn watch(
    shared: Arc<Shared>,
    id: String,
    attempt: Ordinal,
    mut events: Receiver<Arc<EventData>>,
) {
    let polled = shared
        .poll_processes(&id, &attempt, None, Duration::ZERO)
        .await;
    let ControlFlow::Continue(mut tick) = next_look(&shared, polled) else {
        return;
    };
    let mut exit = None;
    let polled = shared.table_read_of(&id);
    let mut screen_read = poll::every(START_SCREEN_READ);
    let mut agent_read = poll::every(OPEN_AGENT_READ);
    let mut command_read = poll::every(OPEN_COMMAND_READ);
    let mut quiet_read = crate::screen_ask::interval();
    let mut stretch = crate::screen_ask::Stretch::default();
    let mut was_reading = true;
    loop {
        let reading = shared.start_screen_on_core(&id).await.is_some();
        if reading && !was_reading {
            screen_read.reset_after(SCREEN_SETTLE);
        }
        was_reading = reading;
        let open_agents = shared.open_agents(&id);
        let open_commands = shared.open_commands(&id);
        let observation = tokio::select! {
            _ = quiet_read.tick(), if shared.decide.screen_ask_wanted() => {
                shared.screen_ask_step(&id, &attempt, &mut stretch).await;
                continue;
            }
            _ = screen_read.tick(), if reading => match shared.start_screen_on_core(&id).await {
                Some(lines) => Observation::Screen(lines),
                None => continue,
            },
            _ = agent_read.tick(), if !open_agents.is_empty() => {
                shared.close_ended(&id, &attempt, open_agents, crate::codex::agent_over).await;
                continue;
            }
            _ = command_read.tick(), if !open_commands.is_empty() => {
                shared.close_ended(&id, &attempt, open_commands, crate::codex::command_over).await;
                continue;
            }
            () = polled.notified() => {
                let polled = shared.poll_processes(&id, &attempt, None, Duration::ZERO).await;
                let ControlFlow::Continue(next) = next_look(&shared, polled) else {
                    return;
                };
                tick = next;
                continue;
            }
            event = events.recv() => match event.map(Arc::unwrap_or_clone) {
                Ok(EventData::TerminalTitle(title)) => Observation::Title(title.title),
                Ok(EventData::TerminalExited(exited)) => {
                    exit = Some(exited.code);
                    Observation::Exit { code: exited.code }
                }
                Ok(_) | Err(RecvError::Lagged(_)) => continue,
                Err(RecvError::Closed) => return,
            },
            () = sleep_until(tick.unwrap_or_else(Instant::now)), if tick.is_some() => {
                exit.map_or(Observation::Tick, |code| Observation::Exit { code })
            }
        };
        let max_age = if matches!(observation, Observation::Tick | Observation::Screen(_)) {
            ps_table::MAX_AGE
        } else {
            Duration::ZERO
        };
        let looked = match shared
            .observe_on_core(Actor::daemon(), &id, &attempt, observation)
            .await
        {
            Ok(_) if exit.is_some() => return,
            Ok(tick_at) => shared.poll_processes(&id, &attempt, tick_at, max_age).await,
            Err(err) => Err(err),
        };
        let ControlFlow::Continue(next) = next_look(&shared, looked) else {
            return;
        };
        tick = next;
    }
}

fn next_look(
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
