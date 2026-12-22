use super::*;

impl Shared {
    pub(super) fn quiet_prompt_ends_turn(&self, id: &str, terminal_id: &str) -> bool {
        let attempt = match self.runs().slot(id) {
            Some(Slot::Running(run)) => run.attempt().to_owned(),
            _ => return false,
        };
        let quiet = self
            .terminals
            .read_screen(terminal_id, None)
            .is_ok_and(|screen| claude_code::starting::quiet_prompt(&screen.lines));
        if !quiet
            || self
                .observe(Actor::daemon(), id, &attempt, Observation::QuietPrompt)
                .is_err()
        {
            return false;
        }
        let idle = matches!(
            self.runs().slot(id),
            Some(Slot::Running(run))
                if run.view().status.as_ref().is_some_and(|status| status.kind == Kind::Idle)
        );
        if idle && let Some(Slot::Running(run)) = self.runs().slot_mut(id) {
            run.take_interrupt();
        }
        idle
    }

    pub(super) async fn await_interrupt(
        &self,
        id: &str,
        terminal_id: &str,
        acked: oneshot::Receiver<()>,
    ) -> bool {
        let bound = self.steer.interrupt_bound;
        let poll = crate::INTERRUPT_POLL.min(bound / 10);
        let deadline = tokio::time::Instant::now() + bound;
        tokio::pin!(acked);
        loop {
            let left = deadline.saturating_duration_since(tokio::time::Instant::now());
            match tokio::time::timeout(poll.min(left), &mut acked).await {
                Ok(Ok(())) => return true,
                Ok(Err(_)) => break,
                Err(_) if left > poll => {
                    if self.quiet_prompt_ends_turn(id, terminal_id) {
                        return true;
                    }
                }
                Err(_) => break,
            }
        }
        self.quiet_prompt_ends_turn(id, terminal_id)
    }
}
