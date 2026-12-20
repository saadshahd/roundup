//! U7946a, U7951a, U9571a, U9571b: the bound on a spawn's first prompt, and that prompt typed
//! when its inbox note started no turn.

use super::*;
use crate::steer_error::SteerError;

/// U9571b: how often a running bound reads the Daemon's clock, so a clock that jumps ahead (a
/// sleeping Mac, an injected test clock) ends the bound without waiting out the timer.
const BOUND_READ: Duration = Duration::from_secs(1);

impl Shared {
    /// U7946a: `FIRST_PROMPT_BOUND` after a spawn, a first prompt without a receipt leaves `prepared`
    /// for `uncertain`, with the cause its parent reads on `agent.instructions`.
    /// U7951a: `started` is the delivery's own start time on `clock`, so a re-armed bound counts
    /// only what is left of it. The bound ends when either the timer or `clock` says it passed.
    /// U9571b: a child that sent no Signal by then is no longer `starting`: it settles to `idle`,
    /// and Messages and `agent.prompt` stop waiting behind its first prompt.
    pub(super) fn bound_first_prompt(&self, id: &str, attempt: &str, started: i64) {
        let Some(shared) = self.me.upgrade() else {
            return;
        };
        let (id, attempt) = (id.to_owned(), attempt.to_owned());
        tokio::spawn(async move {
            let mut started = started;
            loop {
                let left = || {
                    let spent = Duration::from_millis(
                        (shared.clock)().saturating_sub(started).max(0) as u64,
                    );
                    shared.first_prompt_bound.saturating_sub(spent)
                };
                let mut read = tokio::time::interval(BOUND_READ);
                let clock_passed = async {
                    while !left().is_zero() {
                        read.tick().await;
                    }
                };
                let _ = tokio::time::timeout_at(Instant::now() + left(), clock_passed).await;
                if !shared.asking_before_start(&id, &attempt) {
                    break;
                }
                while shared.asking_before_start(&id, &attempt) {
                    let _ =
                        tokio::time::timeout(BOUND_READ, shared.events.observed.notified()).await;
                }
                started = (shared.clock)();
            }
            let cause = format!(
                "no receipt within {} s of the spawn",
                shared.first_prompt_bound.as_secs_f64()
            );
            match crate::rail::agent_id(&id).and_then(|agent| {
                shared
                    .rail()
                    .expire_first_instruction(agent, &attempt, &cause)
            }) {
                Ok(true) => {
                    log::warn!("agents: prompt not delivered to {id}: {cause}");
                    shared.lapse_silent_start(&id, &attempt);
                }
                Ok(false) => {}
                Err(err) => log::warn!("agents: delivery bound of {id}: {err}"),
            }
        });
    }

    fn asking_before_start(&self, id: &str, attempt: &str) -> bool {
        match self.runs().slot(id) {
            Some(Slot::Running(run)) => {
                run.attempt() == attempt
                    && !run.ended()
                    && run.signals() == 0
                    && run
                        .view()
                        .status
                        .as_ref()
                        .is_some_and(|s| s.kind == Kind::NeedsYou)
            }
            _ => false,
        }
    }

    /// U9571b: the bound passed; a child that sent no Signal gives up its `starting` Status.
    fn lapse_silent_start(&self, id: &str, attempt: &str) {
        let silent = match self.runs().slot_mut(id) {
            Some(Slot::Running(run)) if run.attempt() == attempt && run.signals() == 0 => {
                run.first_mut().lapse();
                true
            }
            _ => false,
        };
        if !silent {
            return;
        }
        if let Err(err) = self.observe(Actor::daemon(), id, attempt, Observation::Silent) {
            log::warn!("agents: {id} kept its starting Status past the bound: {err}");
        }
        self.events.observed.notify_waiters();
    }

    /// U7951a: a Daemon reopen drops the timers of `bound_first_prompt`, so arm each delivery still
    /// `prepared` again from its saved start time.
    pub(super) fn rearm_first_prompt_bounds(&self) {
        let prepared = match self.rail().prepared_first_instructions() {
            Ok(prepared) => prepared,
            Err(err) => {
                log::warn!("agents: delivery bounds not re-armed: {err}");
                return;
            }
        };
        for (agent, attempt, started) in prepared {
            self.bound_first_prompt(&agent, &attempt, started);
        }
    }

    /// U9571a: an idle Claude Code takes no turn from an inbox note. Called once the note of `id`'s
    /// first prompt went: when its session has started and no Signal follows within
    /// `first_note_grace`, the prompt is typed and submitted once. U9571e: every Terminal title the
    /// child sets restarts that grace, since a child still loading reads the note late and takes
    /// its turn from it. `None`: the note started a turn,
    /// the session never started, or the Attempt is gone or its bound passed, so nothing is typed.
    pub(super) async fn type_unread_first_prompt(
        &self,
        id: &str,
        attempt: &str,
        text: &str,
    ) -> Option<Result<(), SteerError>> {
        // A `SessionStart` is no sign the note was read, so the grace counts from it.
        let started = self.until_start(id, attempt, |now| now.is_none_or(|(started, ..)| started));
        let _ = tokio::time::timeout(self.first_prompt_bound, started).await;
        let Some((true, heard, mut titles)) = self.start_of(id, attempt) else {
            return None;
        };
        loop {
            let read = self.until_start(id, attempt, |now| {
                now.is_none_or(|(_, signals, now_titles)| signals != heard || now_titles != titles)
            });
            if tokio::time::timeout(self.first_note_grace, read)
                .await
                .is_err()
            {
                break;
            }
            match self.start_of(id, attempt) {
                Some((_, signals, now_titles)) if signals == heard => titles = now_titles,
                _ => return None,
            }
        }
        // The note's `Delivered` read as a turn's start; none came, so the prompt is idle again.
        if let Err(err) = self.observe(Actor::daemon(), id, attempt, Observation::Silent) {
            log::warn!("agents: {id} kept its Message-started Status: {err}");
        }
        let record = PromptRecord {
            attempt: None,
            revision: None,
            written: None,
            retry_enter: true,
        };
        Some(
            self.prompt(id, text, Some(attempt), true, false, Some(record))
                .await,
        )
    }

    /// Whether `id`'s `attempt` has started its session, and its Signal and title counts; `None` once it is
    /// gone, ending, or its first prompt's bound passed.
    fn start_of(&self, id: &str, attempt: &str) -> Option<(bool, u64, u64)> {
        match self.runs().slot(id) {
            Some(Slot::Running(run))
                if run.attempt() == attempt
                    && !run.ended()
                    && !run.closing()
                    && !run.first().lapsed() =>
            {
                Some((run.session_started().is_some(), run.signals(), run.titles()))
            }
            _ => None,
        }
    }

    /// Returns once `done` holds of `start_of`, read again at each Observation.
    async fn until_start(
        &self,
        id: &str,
        attempt: &str,
        done: impl Fn(Option<(bool, u64, u64)>) -> bool,
    ) {
        loop {
            let observed = self.events.observed.notified();
            if done(self.start_of(id, attempt)) {
                return;
            }
            observed.await;
        }
    }
}
