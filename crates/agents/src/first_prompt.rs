use super::*;
use crate::steer_error::SteerError;

const BOUND_READ: Duration = Duration::from_secs(1);

impl Shared {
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
            if shared.stopped_by_door(&id, &attempt) {
                return;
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

    fn stopped_by_door(&self, id: &str, attempt: &str) -> bool {
        matches!(self.runs().slot(id), Some(Slot::Running(run))
            if run.attempt() == attempt
                && run.view().status.as_ref().is_some_and(|s| s.kind == Kind::Done && s.label == "stopped"))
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

    pub(super) fn settle_first_prompt(&self, id: &str, attempt: &str) {
        if let Some(Slot::Running(run)) = self.runs().slot_mut(id)
            && run.attempt() == attempt
        {
            run.first_mut().settle();
        }
        self.events.observed.notify_waiters();
    }

    pub(super) async fn type_unread_first_prompt(
        self: &Arc<Self>,
        id: &str,
        attempt: &str,
        text: &str,
        note: u32,
    ) -> Option<Result<(), SteerError>> {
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
        let received = self
            .events
            .inbox
            .transcript(id)
            .is_some_and(|path| crate::claude_code::inbox::enqueued(&path, text));
        if received {
            return None;
        }
        if let Err(err) = self.observe(Actor::daemon(), id, attempt, Observation::Silent) {
            log::warn!("agents: {id} kept its Message-started Status: {err}");
        }
        let record = PromptRecord {
            attempt: None,
            revision: None,
            written: None,
            retry_enter: true,
        };
        let taken_back = self.wiring.take_back(note).await.unwrap_or_else(|err| {
            log::warn!("agents: the waiting note of {id} was not taken back: {err}");
            false
        });
        let typed = Arc::clone(self)
            .prompt(id, text, Some(attempt), true, false, Some(record))
            .await;
        if taken_back && matches!(typed, Err(SteerError::Refused(_))) {
            let again = self
                .coordinate(Actor::daemon(), id, Some(attempt), text.to_owned())
                .await;
            return Some(again.map(drop));
        }
        Some(typed)
    }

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
