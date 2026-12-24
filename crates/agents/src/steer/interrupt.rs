use super::*;

impl Shared {
    /// H13, H16: the other place a Terminal is written on an Agent's behalf. One `ESC` goes out
    /// when `id` has a turn to end; this returns when the Agent's title shows it is no longer
    /// working (`Kind::Idle`) or a question's Kind leaves `needs-you` (H4702a). Physical completion precedes the title timeout; `NOT_ACKED`
    /// means the Escape was written but its outcome is uncertain. Nothing is retried.
    pub(crate) async fn interrupt(&self, id: &str, by_door: bool) -> Result<(), RpcError> {
        let name = self.rail().name_or_gone(id)?;
        let not_found = || RpcError::not_found(format!("{name} is not running"));
        let (terminal_id, acked) = {
            let mut runs = self.runs();
            let Some(Slot::Running(run)) = runs.slot_mut(id) else {
                return Err(match runs.slot(id) {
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
            (run.terminal_id().to_owned(), acked)
        };
        // B6: an enqueue acknowledgement cannot bound the Escape's effect. Await its
        // physical completion so no timeout result leaves a future write behind.
        let written = self
            .terminals
            .write_with(&terminal_id, |writer| {
                writer
                    .write_all(&claude_code::submit::interrupt_bytes())
                    .and_then(|()| writer.flush())
                    .map_err(|err| {
                        RpcError::unknown_outcome(format!(
                            "Interrupt bytes may have been written: {err}"
                        ))
                    })
            })
            .await;
        if written.is_ok() {
            if by_door && let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
                run.set_door_interrupted(true);
            }
            // TS11: the Esc may leave no title, so the watcher reads the Adapter's next Tick now.
            self.wake_table_read(id);
        }
        let error = match written {
            Err(err) => {
                let name = self.rail().name_or_gone(id)?;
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
                if self.await_interrupt(id, &terminal_id, acked).await {
                    return Ok(());
                }
                let name = self.rail().name_or_gone(id)?;
                log::warn!(
                    "agents: {id}: the title did not change after the interrupt; {}",
                    self.screen_tail(&terminal_id)
                );
                self.watch_late_prompt(id, &terminal_id);
                RpcError::new(code::NOT_ACKED, self.unacked_interrupt(id, &name))
            }
        };
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.take_interrupt();
        }
        Err(error)
    }
}
