use super::*;
use crate::core::here;

impl Shared {
    pub(super) fn screen_tail(&self, terminal_id: &str) -> String {
        let Ok(screen) = self.terminals.read_screen(terminal_id, None) else {
            return "the screen could not be read".to_owned();
        };
        let mut rows: Vec<&str> = screen
            .lines
            .iter()
            .rev()
            .map(|line| line.trim())
            .filter(|line| !line.is_empty())
            .take(5)
            .collect();
        rows.reverse();
        let tail = rows.join(" / ");
        let end = (0..=tail.len().min(500))
            .rev()
            .find(|&end| tail.is_char_boundary(end))
            .unwrap_or(0);
        format!("screen: {}", tail.get(..end).unwrap_or_default())
    }

    pub(super) async fn interrupt_refusal(self: &Arc<Self>, id: &str, terminal_id: &str) -> String {
        let (id, terminal_id) = (id.to_owned(), terminal_id.to_owned());
        self.on_state(here!(), move |state| {
            let (kind, marked) = match state.runs().slot(&id) {
                Some(Slot::Running(run)) => (
                    run.view().status.as_ref().map(|status| status.kind),
                    run.interrupt_marked(),
                ),
                _ => (None, false),
            };
            let quiet = state
                .shared()
                .terminals
                .read_screen(&terminal_id, None)
                .is_ok_and(|screen| claude_code::starting::quiet_prompt(&screen.lines));
            let kind = kind.map_or_else(|| "none".to_owned(), |kind| format!("{kind:?}"));
            format!(
                "kind: {kind}, interrupt mark: {}, quiet prompt: {}",
                if marked { "yes" } else { "no" },
                if quiet { "yes" } else { "no" }
            )
        })
        .await
    }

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

    pub(super) async fn watch_late_prompt(self: &Arc<Self>, id: &str, terminal_id: &str) {
        let shared = Arc::clone(self);
        let key = id.to_owned();
        let seen = self
            .on_state(here!(), move |state| {
                let runs = state.runs();
                let Some(Slot::Running(run)) = runs.slot(&key) else {
                    return None;
                };
                let finished = run
                    .view()
                    .status
                    .as_ref()
                    .map(|status| status.finished.clone());
                Some((run.attempt().to_owned(), finished))
            })
            .await;
        let Some((attempt, finished)) = seen else {
            return;
        };
        let (id, terminal_id) = (id.to_owned(), terminal_id.to_owned());
        let poll = crate::INTERRUPT_POLL.min(shared.steer.interrupt_bound / 10);
        tokio::spawn(async move {
            let mut tick = tokio::time::interval(poll);
            loop {
                tick.tick().await;
                let (key, terminal) = (id.clone(), terminal_id.clone());
                let (attempt, finished) = (attempt.clone(), finished.clone());
                let ends = shared
                    .on_state(here!(), move |state| {
                        let watching = match state.runs().slot(&key) {
                            Some(Slot::Running(run)) => {
                                !run.ended()
                                    && run.attempt() == attempt
                                    && run.view().status.as_ref().is_some_and(|status| {
                                        status.kind == Kind::Working
                                            && Some(&status.finished) == finished.as_ref()
                                    })
                            }
                            _ => false,
                        };
                        !watching || state.shared().quiet_prompt_ends_turn(&key, &terminal)
                    })
                    .await;
                if ends {
                    return;
                }
            }
        });
    }

    pub(super) async fn await_interrupt(
        self: &Arc<Self>,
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
                    if self.quiet_on_core(id, terminal_id).await {
                        return true;
                    }
                }
                Err(_) => break,
            }
        }
        self.quiet_on_core(id, terminal_id).await
    }

    async fn quiet_on_core(self: &Arc<Self>, id: &str, terminal_id: &str) -> bool {
        let (id, terminal_id) = (id.to_owned(), terminal_id.to_owned());
        self.on_core(here!(), move |shared| {
            shared.quiet_prompt_ends_turn(&id, &terminal_id)
        })
        .await
    }
}
