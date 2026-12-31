use super::*;

impl Shared {
    pub(crate) async fn interrupt(
        self: &Arc<Self>,
        id: &str,
        by_door: bool,
    ) -> Result<(), RpcError> {
        let name = self.name_of(id).await?;
        let (terminal_id, acked) = {
            let (target, name) = (id.to_owned(), name.clone());
            self.on_state(here!(), move |state| {
                let not_found = || RpcError::not_found(format!("{name} is not running"));
                let mut runs = state.runs();
                let Some(Slot::Running(run)) = runs.slot_mut(&target) else {
                    return Err(match runs.slot(&target) {
                        Some(Slot::Starting { .. } | Slot::Resuming { .. }) => RpcError::new(
                            code::NOT_RUNNING,
                            format!("{name} has no turn to interrupt yet"),
                        ),
                        _ => not_found(),
                    });
                };
                if run.ended() || run.closing() {
                    return Err(not_found());
                }
                let kind = run
                    .view()
                    .status
                    .as_ref()
                    .map_or(Kind::Working, |status| status.kind);
                if matches!(kind, Kind::Idle | Kind::Done | Kind::Error) {
                    return Err(RpcError::new(
                        code::NOT_RUNNING,
                        format!("{name} is {kind:?}, with no turn to interrupt"),
                    ));
                }
                if run.interrupt_waiting() {
                    return Err(RpcError::conflict(format!(
                        "{name} is already being interrupted"
                    )));
                }
                let (waiting, acked) = oneshot::channel();
                run.wait_for_interrupt(waiting);
                Ok((run.terminal_id().to_owned(), acked))
            })
            .await?
        };
        let written = self.write_interrupt(&terminal_id).await;
        if written.is_ok() {
            if by_door {
                let target = id.to_owned();
                self.on_state(here!(), move |state| {
                    if let Some(Slot::Running(run)) = state.runs().slot_mut(&target) {
                        run.set_door_interrupted(true);
                    }
                })
                .await;
            }
            self.wake_table_read(id);
        }
        let error = match written {
            Err(err) => {
                let name = self.name_of(id).await?;
                log::warn!(
                    "agents: could not write the interrupt to terminal {terminal_id}: {err}"
                );
                if err.code == code::UNKNOWN_OUTCOME {
                    RpcError::unknown_outcome(format!(
                        "{name}: Interrupt outcome uncertain; do not retry: {err}"
                    ))
                } else {
                    RpcError::new(
                        err.code,
                        format!("{name}: Interrupt refused; no bytes written: {err}"),
                    )
                }
            }
            Ok(()) => {
                let trace = match self.await_interrupt(id, &terminal_id, acked).await {
                    Ok(()) => return Ok(()),
                    Err(trace) => trace,
                };
                let name = self.name_of(id).await?;
                let why = self.interrupt_refusal(id, &terminal_id, &trace).await;
                log::warn!(
                    "agents: {id}: the title did not change after the interrupt; {why}; {}",
                    self.screen_tail(&terminal_id)
                );
                self.watch_late_prompt(id, &terminal_id).await;
                RpcError::new(code::NOT_ACKED, self.unacked_interrupt(id, &name).await)
            }
        };
        let target = id.to_owned();
        self.on_state(here!(), move |state| {
            if let Some(Slot::Running(run)) = state.runs().slot_mut(&target) {
                run.take_interrupt();
            }
        })
        .await;
        Err(error)
    }
}
